//! Value-preserving change of base currency (PHP `ShopCurrency::rebase`), one transaction.
//!
//! Prices stored in the base currency are multiplied by `r` (the new base's rate in old-base units), every
//! exchange rate is divided by `r`, the new base gets exactly 1 and the old base the rate the owner gave.
//! Order snapshots (`shop_order*`) are never touched. The change is noted instead ([`changes`]), so that a sum over older
//! orders can still be told in the new base currency (ADR-shop-admin-report-figures).
//!
//! Every currency row is read and locked inside the transaction, so a second request (a double submit, or
//! a rate edited at the same moment) waits and then sees the new base instead of applying `r` twice.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-story US-SADM-revenue-semantics
// @aidlc-adr ADR-compat-foundation-money-decimal-base-currency
// @aidlc-adr ADR-shop-admin-report-figures

use gp247_core::kernel::{DomainError, StoreId};
use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};

use crate::compat_foundation::domain::currency_rebase::{RebaseRequest, rebase_factor};

/// One currency row as the rebase reads it.
type CurrencyRow = (String, i16, i16, Decimal);

/// Makes `new_base` the base currency, giving the outgoing base `rate_for_old_base`.
///
/// Errors: [`DomainError`] when there is not exactly one base currency, the target is missing, inactive or
/// already the base, a rate is invalid, or a rate would round to zero in its stored precision; database
/// errors (for example a price overflowing its column). Nothing is changed on any error.
///
/// AI-DLC: unit compat-foundation · story US-CMP-base-currency-explicit
pub async fn rebase(new_base: &str, rate_for_old_base: &Decimal) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let rows: Vec<CurrencyRow> = db::query!(
            tx,
            "SELECT code, status, is_base, exchange_rate FROM gp247_shop_currency ORDER BY code FOR UPDATE"
        )
        .select_as()
        .await?;
        let (old_base, target, factor) = checked_plan(&rows, new_base, rate_for_old_base)?;
        apply(tx, &factor, &old_base, &target, rate_for_old_base).await?;
        note(tx, &factor, &old_base, &target).await?;
        let zero_rates = db::query!(tx, "SELECT COUNT(*) FROM gp247_shop_currency WHERE exchange_rate <= 0")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        if zero_rates > 0 {
            // WHY: `numeric(16,6)` rounds tiny quotients to 0, which would show free prices and break rates.
            return Err(DomainError::invalid("exchange_rate", "a rate would round to zero after the rebase").into());
        }
        Ok(())
    })
    .await
}

/// Setting (store `0`) that holds the changes of the base currency, oldest first.
const CHANGES_KEY: &str = "shop_base_currency_changes";

/// A change of the base currency.
///
/// AI-DLC: unit compat-foundation · story US-SADM-revenue-semantics
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseChange {
    /// When, in UTC (`2026-12-27 09:30:00`), as orders note when they were placed.
    pub at: String,
    /// The base before.
    pub from: String,
    /// The base since.
    pub to: String,
    /// What an amount in the base before is multiplied by to have it in the base since.
    pub factor: Decimal,
}

/// The changes of the base currency, oldest first.
///
/// # Errors
///
/// Database failures, or a note that cannot be read.
///
/// AI-DLC: unit compat-foundation · story US-SADM-revenue-semantics
pub async fn changes() -> laravel::Result<Vec<BaseChange>> {
    let global = StoreId::global();
    let global = global.as_str();
    let noted = db::query!("SELECT value FROM gp247_admin_config WHERE key = {CHANGES_KEY} AND store_id = {global}")
        .scalar::<String>()
        .await?;
    Ok(match noted {
        Some(noted) => serde_json::from_str(&noted)?,
        None => Vec::new(),
    })
}

/// Adds a change to the notes. The currency rows are locked, so two changes come one after the other.
async fn note(tx: &mut Transaction<'_>, factor: &Decimal, from: &str, to: &str) -> laravel::Result<()> {
    // WHY the next full second: orders keep the nearest one, so an order placed just before could seem to be placed after.
    let at = laravel::now().saturating_add(1.second());
    let change = serde_json::to_string(&[BaseChange {
        at: at.strftime("%Y-%m-%d %H:%M:%S").to_string(),
        from: from.to_string(),
        to: to.to_string(),
        factor: factor.clone(),
    }])?;
    let global = StoreId::global();
    let global = global.as_str();
    db::query!(
        tx,
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id, created_at, updated_at)
           VALUES ('gp247_cart', 'shop_base_currency', {CHANGES_KEY}, {change}, {global}, now(), now())
           ON CONFLICT (key, store_id) DO UPDATE
           SET value = (gp247_admin_config.value::jsonb || EXCLUDED.value::jsonb)::text, updated_at = now()"#
    )
    .insert()
    .await?;
    Ok(())
}

/// Validates the request against the locked rows: returns the current base, the target and the factor `r`.
fn checked_plan(
    rows: &[CurrencyRow],
    new_base: &str,
    rate_for_old_base: &Decimal,
) -> Result<(String, String, Decimal), DomainError> {
    let mut bases = rows.iter().filter(|r| r.2 == 1);
    let old = bases
        .next()
        .ok_or_else(|| DomainError::Conflict("no base currency".into()))?;
    if bases.next().is_some() {
        return Err(DomainError::Conflict("more than one base currency".into()));
    }
    let target = rows
        .iter()
        .find(|r| r.0 == new_base)
        .ok_or(DomainError::NotFound { entity: "currency" })?;
    let factor = rebase_factor(&RebaseRequest {
        old_base: &old.0,
        new_base: &target.0,
        new_base_active: target.1 == 1,
        new_base_rate: &target.3,
        rate_for_old_base,
    })?;
    Ok((old.0.clone(), target.0.clone(), factor))
}

/// The six writes of a rebase, in the order PHP runs them.
async fn apply(
    tx: &mut Transaction<'_>,
    factor: &Decimal,
    old_base: &str,
    target: &str,
    rate_for_old_base: &Decimal,
) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE gp247_shop_product SET price = price * {factor}, cost = cost * {factor},
                updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE gp247_shop_product_attribute SET add_price = add_price * {factor}"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE gp247_shop_product_promotion SET price_promotion = price_promotion * {factor}"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE gp247_shop_currency SET exchange_rate = exchange_rate / {factor}"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE gp247_shop_currency SET exchange_rate = 1, is_base = 1 WHERE code = {target}"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE gp247_shop_currency SET exchange_rate = {rate_for_old_base}, is_base = 0 WHERE code = {old_base}"
    )
    .update()
    .await?;
    Ok(())
}
