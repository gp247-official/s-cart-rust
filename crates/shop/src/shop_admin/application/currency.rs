//! Currencies (US-SADM-005): the one write path of `gp247_shop_currency` (ADR-shop-admin-currency-base-invariant).
//! Every write locks the currency rows in code order (the order the base change locks them), reads what the
//! stored data says about the currency, and refuses edits of the base, deletions for the four reasons of S-Cart PHP
//! and the switch-off of a store's default currency. Currencies are shared by every store: only the root store
//! writes them. Changing the base goes through the value-preserving rebase of compat-foundation.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-story US-SADM-currency-delete-guard
// @aidlc-story US-SADM-currency-rebase-ui
// @aidlc-adr ADR-shop-admin-currency-base-invariant

use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::kernel::{DomainError, ExchangeRate};
use laravel::db::{self, col, values};
use laravel::event::Event;
use laravel::numeric::Decimal;
use laravel::pagination::Paginator;
use serde::Serialize;

use super::context::{WriteContext, WriteOutcome};
use super::events::catalog_changed;
use super::records::ordered;
use crate::compat_foundation::application::currency_rebase;
use crate::shop_admin::domain::currency_rules::{
    CurrencyFacts, CurrencyFields, CurrencyInput, delete_block, edit_problems, opened_on_another_base, review,
    suggested_old_base_rate,
};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};
use crate::storefront::application::display_currency::CURRENCY_GROUP;

/// Table of currencies.
pub const TABLE: &str = "gp247_shop_currency";

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.currency.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "code",
        label: "admin.currency.code",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "exchange_rate",
        label: "admin.currency.exchange_rate",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "sort",
        label: "admin.currency.sort",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "admin.currency.status",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; currencies in their sort order.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "sort",
    default_dir: SortDir::Asc,
};

/// A currency as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyRow {
    /// Id.
    pub id: i32,
    /// Name.
    pub name: String,
    /// Code.
    pub code: String,
    /// Symbol.
    pub symbol: String,
    /// Exchange rate as stored (an exact decimal, sent to the page as text).
    pub exchange_rate: Decimal,
    /// Decimal places shown.
    pub precision: i16,
    /// `1` symbol first.
    pub symbol_first: i16,
    /// Thousands separator.
    pub thousands: String,
    /// `1` offered on the storefront.
    pub status: i16,
    /// `1` the base currency.
    pub is_base: i16,
    /// Sort position.
    pub sort: i32,
}

/// Columns read for a row.
const SELECT: [&str; 11] = [
    "id",
    "name",
    "code",
    "symbol",
    "exchange_rate",
    "precision",
    "symbol_first",
    "thousands",
    "status",
    "is_base",
    "sort",
];

/// Currencies changed by an administrator (dispatched inside the write; listeners run after commit).
///
/// AI-DLC: unit shop-admin · story US-SADM-005
#[derive(Debug, Clone, Event)]
pub struct CurrencyChanged {
    /// Codes created, changed or deleted.
    pub codes: Vec<String>,
}

/// Currencies matching the list state.
fn matching(query: &ListQuery) -> db::Builder {
    db::table(TABLE).select(SELECT).filter(keyword_filter(&LIST, query))
}

/// A page of currencies.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery) -> laravel::Result<Paginator<CurrencyRow>> {
    ordered(matching(query), query, "id")
        .paginate::<CurrencyRow>(query.per_page)
        .page(query.page)
        .await
}

/// Currency `id`.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: i32) -> laravel::Result<Option<CurrencyRow>> {
    db::table(TABLE)
        .select(SELECT)
        .filter(col("id").eq(id))
        .first::<CurrencyRow>()
        .await
}

/// Active currencies other than the base: the targets of a base change, with the suggested rate for the outgoing
/// base.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-rebase-ui
pub async fn rebase_targets() -> laravel::Result<Vec<(CurrencyRow, Option<String>)>> {
    let rows: Vec<CurrencyRow> = db::query!(
        "SELECT id, name, code, symbol, exchange_rate, precision, symbol_first, thousands,
                status, is_base, sort
         FROM gp247_shop_currency WHERE status = 1 AND is_base = 0 ORDER BY sort, code"
    )
    .select_as()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let suggestion = suggested_old_base_rate(&row.exchange_rate).map(|rate| rate.to_string());
            (row, suggestion)
        })
        .collect())
}

/// Locks every currency row in code order, the order the base change uses (no deadlock between the two).
async fn lock_currencies() -> laravel::Result<Vec<(i32, String, i16, i16)>> {
    db::query!("SELECT id, code, is_base, status FROM gp247_shop_currency ORDER BY code FOR UPDATE")
        .select_as::<(i32, String, i16, i16)>()
        .await
}

/// What stored data says about currency `code`, read after the rows are locked.
async fn facts(rows: &[(i32, String, i16, i16)], code: &str) -> laravel::Result<CurrencyFacts> {
    let row = rows.iter().find(|row| row.1 == code);
    let store_defaults = db::query!("SELECT COUNT(*) FROM gp247_admin_store WHERE currency = {code}::text")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let has_orders = db::query!("SELECT EXISTS (SELECT 1 FROM gp247_shop_order WHERE currency = {code}::text)")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    Ok(CurrencyFacts {
        is_base: row.is_some_and(|row| row.2 == 1),
        active: row.is_some_and(|row| row.3 == 1),
        store_defaults: u64::try_from(store_defaults).unwrap_or(0),
        has_orders,
        active_count: rows.iter().filter(|row| row.3 == 1).count() as u64,
    })
}

/// Refusal of a write outside the root store.
fn root_only() -> Vec<CatalogProblem> {
    vec![CatalogProblem::new("code", CatalogRule::RootOnly)]
}

/// Code of the base among the locked `rows`.
fn base_code(rows: &[(i32, String, i16, i16)]) -> Option<&str> {
    rows.iter().find(|row| row.2 == 1).map(|row| row.1.as_str())
}

/// Refusal, on `field`, of a form opened before the base changed: its rates are measured against the former base.
fn base_changed(field: &str) -> Vec<CatalogProblem> {
    vec![CatalogProblem::new(
        field,
        CatalogRule::Explained {
            key: "admin.currency.base_changed",
            count: None,
        },
    )]
}

/// Whether another currency already uses `code` (any letter case, as S-Cart PHP's MySQL collation).
async fn code_taken(code: &str, except: Option<i32>) -> laravel::Result<bool> {
    let except = except.unwrap_or(0);
    Ok(db::query!(
        "SELECT EXISTS (SELECT 1 FROM gp247_shop_currency WHERE lower(code) = lower({code}::text) AND id <> {except})"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

/// Moves the cache versions the storefront reads currencies and prices through.
async fn currencies_changed() {
    if let Err(error) = CacheStoreVersion.bump(CURRENCY_GROUP).await {
        laravel::report(laravel::Error::msg(format!(
            "currency cache version could not be moved ({error}); storefront may show old rates until it expires"
        )));
    }
}

/// Creates (`id` = `None`) or changes a currency. Of the base currency only what says how amounts look is written: every
/// price is stored in it, so its code, rate and status stay.
///
/// Parameters: `opened_base` — code of the base when the form was opened, `None` for a caller without a form. WHY: a base
/// change recomputes every rate, so a form opened before it holds a rate that would undo the new one, and is refused.
/// The form of the former base itself is accepted: its code, rate and status were locked, and only its look is written.
///
/// # Errors
///
/// Outer: database failures. Inner: refused fields, a form opened before the base changed, a store's default
/// switched off or renamed, a write outside the root store (nothing written).
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub async fn save(
    context: &WriteContext,
    id: Option<i32>,
    input: &CurrencyInput,
    opened_base: Option<&str>,
) -> laravel::Result<WriteOutcome<i32>> {
    if !context.root {
        return Ok(Err(root_only()));
    }
    let outcome = db::transaction(async |_| {
        let rows = lock_currencies().await?;
        let stored = match id {
            Some(id) => match rows.iter().find(|row| row.0 == id) {
                Some(stored) => Some(stored),
                None => return Ok(Err(vec![CatalogProblem::new("code", CatalogRule::Unknown)])),
            },
            None => None,
        };
        let opened_as_base = stored.is_some_and(|row| opened_base == Some(row.1.as_str()));
        if !opened_as_base && opened_on_another_base(opened_base, base_code(&rows)) {
            return Ok(Err(base_changed("opened_base")));
        }
        if let Some((id, code, is_base, _)) = stored
            && (*is_base == 1 || opened_as_base)
        {
            // The three fields that stay are not looked at, so what the form says about them is no reason to refuse it.
            let shown = CurrencyInput {
                code: code.clone(),
                exchange_rate: "1".into(),
                status: "1".into(),
                ..input.clone()
            };
            let fields = match review(&shown) {
                Ok(fields) => fields,
                Err(problems) => return Ok(Err(problems)),
            };
            update_look(*id, &fields).await?;
            changed(code).await?;
            return Ok(Ok(*id));
        }
        let fields = match review(input) {
            Ok(fields) => fields,
            Err(problems) => return Ok(Err(problems)),
        };
        // WHY: checked under the lock on every currency row, so two requests cannot both add `usd` and `USD`.
        if code_taken(&fields.code, id).await? {
            return Ok(Err(vec![CatalogProblem::new("code", CatalogRule::Taken)]));
        }
        let id = match stored {
            Some((id, code, ..)) => {
                let problems = edit_problems(&facts(&rows, code).await?, code, &fields);
                if !problems.is_empty() {
                    return Ok(Err(problems));
                }
                update_row(*id, &fields).await?;
                *id
            }
            None => insert_row(&fields).await?,
        };
        changed(&fields.code).await?;
        Ok(Ok(id))
    })
    .await?;
    if outcome.is_ok() {
        currencies_changed().await;
    }
    Ok(outcome)
}

/// Tells who listens that currency `code` changed.
async fn changed(code: &str) -> laravel::Result<()> {
    CurrencyChanged {
        codes: vec![code.to_string()],
    }
    .dispatch()
    .await
}

/// Inserts a new currency (never the base: only the base change sets that flag).
async fn insert_row(fields: &CurrencyFields) -> laravel::Result<i32> {
    let now = laravel::now();
    let (name, code, symbol) = (fields.name.as_str(), fields.code.as_str(), fields.symbol.as_str());
    let (rate, thousands) = (fields.exchange_rate.clone(), fields.thousands.as_str());
    let (precision, symbol_first, status, sort) = (fields.precision, fields.symbol_first, fields.status, fields.sort);
    let id: Option<i32> = db::query!(
        "INSERT INTO gp247_shop_currency
            (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort, created_at, updated_at)
         VALUES ({name}::text, {code}::text, {symbol}::text, {rate}, {precision}, {symbol_first},
                 {thousands}::text, {status}, 0, {sort}, {now}, {now})
         RETURNING id"
    )
    .scalar::<i32>()
    .await?;
    id.ok_or_else(|| laravel::Error::msg("currency insert returned no id"))
}

/// Changes currency `id`; `is_base` is never touched here.
async fn update_row(id: i32, fields: &CurrencyFields) -> laravel::Result<()> {
    db::table(TABLE)
        .filter(col("id").eq(id))
        .update(values! {
            name: fields.name.as_str(), code: fields.code.as_str(), symbol: fields.symbol.as_str(),
            exchange_rate: fields.exchange_rate.clone(), precision: fields.precision,
            symbol_first: fields.symbol_first, thousands: fields.thousands.as_str(), status: fields.status,
            sort: fields.sort, updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Changes how amounts of currency `id` look: its name, symbol, separators, decimals and place in lists.
async fn update_look(id: i32, fields: &CurrencyFields) -> laravel::Result<()> {
    db::table(TABLE)
        .filter(col("id").eq(id))
        .update(values! {
            name: fields.name.as_str(), symbol: fields.symbol.as_str(), precision: fields.precision,
            symbol_first: fields.symbol_first, thousands: fields.thousands.as_str(), sort: fields.sort,
            updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Deletes the currencies `ids`, all or none: the first currency the rules protect refuses the whole request and
/// names the reason.
///
/// # Errors
///
/// Outer: database failures. Inner: the protected currency and why (nothing deleted).
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-delete-guard
pub async fn delete(context: &WriteContext, ids: &[i32]) -> laravel::Result<WriteOutcome<u64>> {
    if !context.root {
        return Ok(Err(root_only()));
    }
    let outcome = db::transaction(async |_| {
        let mut rows = lock_currencies().await?;
        let mut codes = Vec::new();
        for id in ids {
            let Some(row) = rows.iter().find(|row| row.0 == *id).cloned() else {
                continue;
            };
            if let Some(block) = delete_block(&facts(&rows, &row.1).await?) {
                return Ok(Err(vec![CatalogProblem::new(
                    row.1.clone(),
                    CatalogRule::Explained {
                        key: block.message_key(),
                        count: None,
                    },
                )]));
            }
            // WHY: deleting several at once must not delete the last active currency through the batch itself.
            rows.retain(|other| other.0 != *id);
            codes.push(row.1);
        }
        if codes.is_empty() {
            return Ok(Ok(0));
        }
        let deleted = db::table(TABLE).filter(col("code").is_in(&codes)).delete().await?;
        CurrencyChanged { codes }.dispatch().await?;
        Ok(Ok(deleted))
    })
    .await?;
    if matches!(outcome, Ok(deleted) if deleted > 0) {
        currencies_changed().await;
    }
    Ok(outcome)
}

/// A base change as the dialog submits it.
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-rebase-ui
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RebaseInput {
    /// Code of the new base.
    pub target: String,
    /// Rate of the outgoing base, in new-base units.
    pub old_base_rate: String,
    /// The administrator confirmed they understood the effect and made a backup.
    pub confirmed: bool,
    /// Code of the base the rate was given for, `None` for a caller without a dialog.
    pub opened_base: Option<String>,
}

/// Makes `input.target` the base currency, preserving every displayed price (compat-foundation rebase); refused
/// unless confirmed, with a real rate (> 0, ≠ 1) and an active target that is not the base, and when another currency
/// became the base since the dialog was opened (the rate given belongs to the former one).
///
/// # Errors
///
/// Outer: database failures. Inner: refused fields (nothing changed).
///
/// AI-DLC: unit shop-admin · story US-SADM-currency-rebase-ui
pub async fn rebase(context: &WriteContext, input: &RebaseInput) -> laravel::Result<WriteOutcome<()>> {
    if !context.root {
        return Ok(Err(root_only()));
    }
    let mut problems = Vec::new();
    if !input.confirmed {
        problems.push(CatalogProblem::new("confirmed", CatalogRule::Required));
    }
    let rate = ExchangeRate::parse(&input.old_base_rate)
        .ok()
        .filter(|rate| *rate != ExchangeRate::one());
    if rate.is_none() {
        problems.push(CatalogProblem::new("old_base_rate", CatalogRule::NotNumber));
    }
    let target = input.target.trim();
    // WHY: the base is compared under the same locks the change runs with, so a second change cannot slip in between.
    let outcome = db::transaction(async |_| {
        let rows = lock_currencies().await?;
        if opened_on_another_base(input.opened_base.as_deref(), base_code(&rows)) {
            return Ok(Err(base_changed("target")));
        }
        if !rows.iter().any(|row| row.1 == target && row.2 == 0 && row.3 == 1) {
            problems.push(CatalogProblem::new("target", CatalogRule::Unknown));
        }
        let (Some(rate), true) = (&rate, problems.is_empty()) else {
            return Ok(Err(std::mem::take(&mut problems)));
        };
        match currency_rebase::rebase(target, rate.value()).await {
            Ok(()) => Ok(Ok(())),
            Err(error) if error.downcast_ref::<DomainError>().is_some() => Ok(Err(vec![CatalogProblem::new(
                "target",
                CatalogRule::Explained {
                    key: "admin.currency.rebase_failed",
                    count: None,
                },
            )])),
            Err(error) => Err(error),
        }
    })
    .await?;
    if outcome.is_err() {
        return Ok(outcome);
    }
    CurrencyChanged {
        codes: vec![target.to_string()],
    }
    .dispatch()
    .await?;
    currencies_changed().await;
    // WHY: prices were multiplied by the factor, so every cached product page is stale too.
    catalog_changed().await;
    Ok(Ok(()))
}
