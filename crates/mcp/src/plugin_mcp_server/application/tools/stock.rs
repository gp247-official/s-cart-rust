//! Goods received or issued outside a sale.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-stock-adjust-write

use gp247_core::compat_foundation::application::api::reading::json_number;
use gp247_core::kernel::StoreId;
use gp247_shop::compat_foundation::application::stock::{StockCommand, StockRefusal, command_stock};
use gp247_shop::compat_foundation::domain::stock_policy::ProductKind;
use gp247_shop::shop_admin::application::gates::product_gates;
use laravel::db;
use laravel::numeric::Decimal;
use serde_json::json;

use super::{Told, typed};
use crate::plugin_mcp_server::application::caller::Caller;
use crate::plugin_mcp_server::application::confirmations::Change;
use crate::plugin_mcp_server::application::plain::plain;
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};

/// Largest difference of one call.
pub const DELTA_MAX: i64 = 1_000_000;
/// Longest reason.
pub const REASON_MAX: usize = 255;
/// Decimal places where the store counts in fractions.
const PLACES: i64 = 2;
const NAME_MAX: usize = 255;
const NEGATIVE: &str = "The stock would fall below zero. Nothing was changed.";
const COMPONENTS: &str = "The stock of a build product comes from its components; adjust those instead.";

const GROUP: &str = "A group has no stock of its own; adjust its products instead.";

/// A product whose stock changes.
#[derive(Debug, db::FromRow)]
struct Goods {
    sku: String,
    name: Option<String>,
    stock: Decimal,
    store_id: Option<String>,
    kind: i16,
}

/// Adds to the stock of a product or takes from it, in two steps. The reason stays in the log of the call.
///
/// # Errors
///
/// A parameter that cannot be meant, no such product, a stock below zero, a build product, a code that does not confirm the change;
/// database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-stock-adjust-write
pub async fn adjust(caller: &Caller, sent: &Arguments) -> Told {
    let id = sent.needed("product_id", 64)?;
    let delta = sent
        .amount("delta", DELTA_MAX)?
        .filter(|delta| *delta != Decimal::from(0))
        .ok_or_else(|| Refusal("delta is required and cannot be zero.".to_owned()))?;
    typed(sent, "reason", REASON_MAX)?;
    let locale = caller.locale.as_str();
    let goods = db::query!(
        "SELECT p.sku, d.name, COALESCE(p.stock, 0) AS stock, p.store_id, COALESCE(p.kind, 0) AS kind
         FROM gp247_shop_product p
         LEFT JOIN gp247_shop_product_description d ON d.product_id = p.id AND d.lang = {locale}
         WHERE p.id = {id}"
    )
    .select_one_as::<Goods>()
    .await?;
    let only = caller.only_store();
    let Some(goods) = goods.filter(|goods| {
        only.as_ref()
            .is_none_or(|store| Some(store.as_str()) == goods.store_id.as_deref())
    }) else {
        return Err(Refusal::not_found().into());
    };
    match ProductKind::from_stored(goods.kind) {
        ProductKind::Build => return Err(Refusal(COMPONENTS.to_owned()).into()),
        ProductKind::Group => return Err(Refusal(GROUP.to_owned()).into()),
        ProductKind::Single => {}
    }
    let store = goods
        .store_id
        .as_deref()
        .and_then(|store| StoreId::parse(store).ok())
        .unwrap_or_else(StoreId::root);
    let fractions = product_gates(&store).await?.decimal_quantities();
    let places = if fractions { PLACES } else { 0 };
    if delta.normalized().fractional_digit_count() > places {
        return Err(Refusal(format!("delta may have at most {places} decimal places in this store.")).into());
    }
    let after = &goods.stock + &delta;
    if after < Decimal::from(0) {
        return Err(Refusal(format!("{NEGATIVE} There are {} in stock.", goods.stock.normalized())).into());
    }
    let change = Change {
        tool: "adjust_stock",
        // WHY not the stock: what comes in or goes out is the same, whatever was sold since the preview.
        terms: json!({ "product_id": id, "delta": delta.normalized().to_string() }),
        preview: json!({
            "product_id": id,
            "sku": plain(&goods.sku, NAME_MAX),
            "name": plain(goods.name.as_deref().unwrap_or_default(), NAME_MAX),
            "stock_before": json_number(&goods.stock),
            "delta": json_number(&delta),
            "stock_after": json_number(&after),
        }),
        caller,
    };
    if let Some(preview) = change.confirmed(sent).await? {
        return Ok(preview);
    }
    let done = command_stock(&[(id.clone(), StockCommand::Add(delta.clone()))]).await?;
    match done.into_iter().next().unwrap_or(Err(StockRefusal::Gone)) {
        Ok(stock) => Ok(json!({
            "applied": true, "product_id": id, "delta": json_number(&delta), "stock": json_number(&stock),
        })),
        Err(StockRefusal::Gone) => Err(Refusal::not_found().into()),
        Err(StockRefusal::Components) => Err(Refusal(COMPONENTS.to_owned()).into()),
        Err(StockRefusal::Group) => Err(Refusal(GROUP.to_owned()).into()),
        Err(StockRefusal::Negative) => Err(Refusal(NEGATIVE.to_owned()).into()),
    }
}
