//! The store and how it sells.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-sales-summary

use gp247_shop::compat_foundation::application::currency::base_currency_code;
use gp247_shop::shop_admin::application::order::queries::{StatusTable, statuses};
use gp247_shop::shop_admin::application::report::sales_of_days;
use gp247_shop::shop_admin::domain::order::status::{CANCELED, DONE, NEW};
use laravel::db;
use laravel::numeric::Decimal;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::{Told, number};
use crate::plugin_mcp_server::application::caller::Caller;
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};

/// Days of a summary nobody named the days of, today included.
const USUAL_DAYS: i32 = 30;

/// What the store is, and what the numbers of its statuses mean.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-sales-summary
pub async fn store_info(caller: &Caller) -> Told {
    let store = caller.store.store();
    let (id, locale) = (store.as_str(), caller.locale.as_str());
    let name = db::query!(
        "SELECT COALESCE(name, '') FROM gp247_admin_store_description WHERE store_id = {id}
         ORDER BY (lang = {locale}) DESC, lang LIMIT 1"
    )
    .scalar::<String>()
    .await?;
    let codes = async |table| -> laravel::Result<Vec<Value>> {
        let known = statuses(table).await?;
        Ok(known
            .into_iter()
            .map(|(id, name)| json!({ "id": id, "name": name }))
            .collect())
    };
    Ok(json!({
        "store_id": id,
        "name": name.unwrap_or_default(),
        "base_currency": base_currency_code().await?.unwrap_or_default(),
        "timezone": "UTC",
        "locale": locale,
        "order_statuses": codes(StatusTable::Order).await?,
        "payment_statuses": codes(StatusTable::Payment).await?,
        "shipping_statuses": codes(StatusTable::Shipping).await?,
    }))
}

/// How the store sold on some days.
///
/// # Errors
///
/// Days that cannot be meant, or too many; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-sales-summary
pub async fn summary(caller: &Caller, sent: &Arguments) -> Told {
    let to = sent.day("to")?.unwrap_or_else(|| laravel::now().date());
    let from = sent
        .day("from")?
        .unwrap_or_else(|| to.saturating_sub((USUAL_DAYS - 1).days()));
    if to < from {
        return Err(Refusal("The end date is before the start date.".to_owned()).into());
    }
    let most = caller.settings.most_range_days();
    let days = (to - from).get_days();
    if i64::from(days) >= most {
        return Err(Refusal(format!("The date range is longer than {most} days.")).into());
    }
    let top = sent.whole("top", 1, 20)?.unwrap_or(5);
    let sales = sales_of_days(&caller.only_store(), from, to, top).await?;
    let in_status = |wanted: i32| {
        sales
            .by_status
            .iter()
            .filter(|(status, _)| *status == wanted)
            .map(|(_, orders)| orders)
            .sum::<i64>()
    };
    let revenue: Vec<Value> = sales
        .completed
        .iter()
        .map(|(currency, amount, orders)| {
            let average = amount / Decimal::from((*orders).max(1));
            json!({
                "currency": currency,
                "amount": number(Some(amount)),
                "orders": orders,
                "average_order": number(Some(&average.round(4))),
            })
        })
        .collect();
    let best: Vec<Value> = sales
        .best_sellers
        .iter()
        .map(|(id, sku, name, qty)| json!({ "product_id": id, "sku": sku, "name": name, "qty": number(Some(qty)) }))
        .collect();
    Ok(json!({
        "from": from.to_string(),
        "to": to.to_string(),
        "revenue": revenue,
        "orders": sales.by_status.iter().map(|(_, orders)| orders).sum::<i64>(),
        "done_orders": in_status(DONE),
        "new_orders": in_status(NEW),
        "canceled_orders": in_status(CANCELED),
        "top_products": best,
        "note": "revenue = sum of total of Done orders, grouped by order currency",
    }))
}
