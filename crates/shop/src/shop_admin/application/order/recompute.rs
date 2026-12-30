//! The one function that writes the money of an order after its lines or fee rows changed (S-Cart PHP
//! `reallocateDiscountAndTax` + `updateSubTotal`, ADR-shop-admin-order-service-layer decision 2): discount shares and
//! taxes of the lines, the figures of the order and its total rows, then what was received from the ledger. Errors
//! roll the caller's transaction back (DO8).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-discount-pre-tax
// @aidlc-story US-SADM-money-sign-convention
// @aidlc-story US-LW-order-money-currency-precision
// @aidlc-adr ADR-shop-admin-order-service-layer
// @aidlc-adr ADR-shop-admin-order-php-deviations
// @aidlc-adr ADR-storefront-checkout-quote-money

use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;

use super::ledger::recalc;
use super::record::LockedOrder;
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_admin::domain::order::lines::MAX_ORDER_AMOUNT;
use crate::shop_admin::domain::order::money::{TOTAL_ROWS, places_of, recompute as compute};

/// Decimals the amounts of `order` are rounded to: those of its currency, at most two. An order holding any finer amount —
/// placed before amounts followed the currency — keeps two, so a later change never rewrites what the customer saw; so
/// does one in a blank or unknown currency.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-LW-order-money-currency-precision
pub async fn money_places(tx: &mut Transaction<'_>, order: &LockedOrder) -> laravel::Result<u32> {
    let (order_id, currency) = (order.id.as_str(), order.currency.trim());
    let precision = db::query!(
        tx,
        "SELECT precision::int FROM gp247_shop_currency WHERE upper(code) = upper({currency}::text) LIMIT 1"
    )
    .scalar::<i32>()
    .await?;
    let places = precision
        .and_then(|precision| u8::try_from(precision).ok())
        .map_or(2, places_of);
    if places >= 2 {
        return Ok(2);
    }
    let digits = i32::try_from(places).unwrap_or(0);
    let finer = db::query!(
        tx,
        "SELECT EXISTS (
             SELECT 1 FROM gp247_shop_order o,
                 LATERAL (VALUES (o.subtotal), (o.tax), (o.shipping), (o.discount), (o.other_fee), (o.total)) AS stored(amount)
             WHERE o.id = {order_id} AND stored.amount <> round(stored.amount, {digits}))
         OR EXISTS (
             SELECT 1 FROM gp247_shop_order_detail d,
                 LATERAL (VALUES (d.total_price), (d.tax), (d.discount)) AS stored(amount)
             WHERE d.order_id = {order_id} AND stored.amount <> round(stored.amount, {digits}))"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    Ok(if finer { 2 } else { places })
}

/// Rewrites the money of `order` (locked by the caller's transaction) from its lines and fee rows.
///
/// # Errors
///
/// Database failures; [`OrderRule::AmountTooLarge`] as the error, so the caller's transaction rolls back.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-discount-pre-tax
pub async fn recompute(tx: &mut Transaction<'_>, order: &LockedOrder) -> laravel::Result<()> {
    let order_id = order.id.as_str();
    let lines: Vec<(String, Decimal, Decimal)> = db::query!(
        tx,
        "SELECT id, total_price, tax_rate FROM gp247_shop_order_detail WHERE order_id = {order_id} ORDER BY created_at, id"
    )
    .select_as()
    .await?;
    let (shipping, discount, other_fee) = db::query!(
        tx,
        "SELECT COALESCE(shipping, 0), COALESCE(discount, 0), COALESCE(other_fee, 0) FROM gp247_shop_order WHERE id = {order_id}"
    )
    .select_as::<(Decimal, Decimal, Decimal)>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    let amounts: Vec<(Decimal, Decimal)> = lines
        .iter()
        .map(|(_, amount, rate)| (amount.clone(), rate.clone()))
        .collect();
    let places = money_places(tx, order).await?;
    let money = compute(&amounts, &shipping, &discount, &other_fee, places);
    if money.subtotal > Decimal::from(MAX_ORDER_AMOUNT) {
        return Err(laravel::Error::from(OrderRule::AmountTooLarge));
    }
    for (index, (line_id, _, _)) in lines.iter().enumerate() {
        let (share, tax) = (&money.shares[index], &money.line_taxes[index]);
        db::query!(
            tx,
            "UPDATE gp247_shop_order_detail SET discount = {share}, tax = {tax},
                    updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
             WHERE id = {line_id}"
        )
        .update()
        .await?;
    }
    let (subtotal, applied, tax, total) = (&money.subtotal, &money.discount, &money.tax, &money.total);
    db::query!(
        tx,
        "UPDATE gp247_shop_order SET subtotal = {subtotal}, discount = {applied}, tax = {tax}, total = {total},
                updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {order_id}"
    )
    .update()
    .await?;
    for (code, sort) in TOTAL_ROWS {
        let value = match code {
            "subtotal" => subtotal,
            "tax" => tax,
            "shipping" => &shipping,
            "discount" => applied,
            "other_fee" => &other_fee,
            _ => total,
        };
        let updated = db::query!(
            tx,
            "UPDATE gp247_shop_order_total SET value = {value}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
             WHERE order_id = {order_id} AND code = {code}"
        )
        .update()
        .await?;
        if updated == 0 {
            let id = laravel::str::uuid7().to_string();
            let title = format!("order.totals.{code}");
            db::query!(
                tx,
                "INSERT INTO gp247_shop_order_total (id, order_id, title, code, value, sort, created_at, updated_at)
                 VALUES ({id}, {order_id}, {title}, {code}, {value}, {sort},
                     (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0))"
            )
            .insert()
            .await?;
        }
    }
    recalc(tx, order).await?;
    Ok(())
}
