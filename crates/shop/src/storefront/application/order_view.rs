//! An order as its customer sees it — the page after placing it, the order history and the message about it — built from
//! what the order stored, never from the shop as it is now: its own currency, names, options and figures
//! (ADR-storefront-customer-mail decision 3).
// @aidlc-unit storefront
// @aidlc-story US-SADM-003
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-city-district
// @aidlc-story US-LW-attribute-slug-order
// @aidlc-adr ADR-storefront-customer-mail
// @aidlc-adr ADR-storefront-checkout-account-php-deviations

use gp247_core::admin_shell::application::translator::Translator;
use gp247_core::kernel::StoreId;
use laravel::db;
use laravel::numeric::Decimal;
use serde::Serialize;

use crate::payment_request::application::service::PaymentContext;
use crate::shop_admin::application::order::queries::{OrderDetail, OrderMoney, StatusTable, detail, statuses};
use crate::shop_shipping::domain::rate::RateSnapshot;

/// A status with its name.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatusView {
    /// Id.
    pub id: i32,
    /// Name.
    pub name: String,
}

/// A chosen option of a line, with the keys the data map gives the options of the cart.
///
/// AI-DLC: unit storefront · story US-LW-attribute-slug-order
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrderOption {
    /// Attribute group name.
    pub group: String,
    /// Option name.
    pub value: String,
    /// Add-on price with the currency, only above zero.
    pub add_price: Option<String>,
    /// Slug naming the variant.
    pub slug: Option<String>,
}

/// A line of the order.
///
/// AI-DLC: unit storefront · story US-LW-attribute-slug-order
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrderItem {
    /// Product id.
    pub id: String,
    /// SKU.
    pub sku: String,
    /// Name when it was ordered.
    pub name: String,
    /// Quantity.
    pub qty: String,
    /// Unit price, with the currency.
    pub price: String,
    /// Unit price as a number.
    pub unit_price: String,
    /// Line price without tax, with the currency.
    pub subtotal: String,
    /// Chosen options.
    pub options: Vec<OrderOption>,
}

/// A figure of the order.
///
/// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TotalRow {
    /// `subtotal`, `tax`, `shipping`, `discount`, `other_fee`, `total`.
    pub code: String,
    /// Label.
    pub title: String,
    /// Amount as a number.
    pub value: String,
    /// Amount with the currency (a discount with its minus).
    pub text: String,
}

/// Where the order goes.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct OrderAddress {
    /// Full name.
    pub name: String,
    /// Phone number.
    pub phone: String,
    /// E-mail.
    pub email: String,
    /// Company.
    pub company: String,
    /// Address on one line.
    pub text: String,
}

/// A shipment a customer can follow.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Tracking {
    /// Tracking number.
    pub code: String,
    /// Page of the carrier (blank when it has none).
    pub url: String,
}

/// The order.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrderView {
    /// Order id.
    pub id: String,
    /// Store of the order.
    #[serde(skip)]
    pub store_id: String,
    /// Customer (`0` for a guest).
    #[serde(skip)]
    pub customer_id: String,
    /// When it was placed, `YYYY-MM-DD HH:MM`.
    pub created_at: String,
    /// Order status.
    pub status: StatusView,
    /// Payment status.
    pub payment_status: StatusView,
    /// Shipping status.
    pub shipping_status: StatusView,
    /// Currency code.
    pub currency: String,
    /// Lines.
    pub items: Vec<OrderItem>,
    /// Figures: the goods, then every row that is not zero, then the total.
    pub totals: Vec<TotalRow>,
    /// Total with the currency.
    pub total: String,
    /// Received with the currency.
    pub received: String,
    /// Still owed with the currency.
    pub balance: String,
    /// Address.
    pub address: OrderAddress,
    /// Name of the payment method (blank when none).
    pub payment_method: String,
    /// Name of the delivery service (blank when none).
    pub shipping_method: String,
    /// Comment of the customer.
    pub comment: String,
    /// Shipments to follow.
    pub tracking: Vec<Tracking>,
    /// Still owed, as a number.
    #[serde(skip)]
    pub owed: Decimal,
    /// Key of the payment method.
    #[serde(skip)]
    pub payment_key: String,
}

/// The order `id` in the language of `texts`; `None` when there is none.
///
/// # Errors
///
/// Database, cache or container failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn order_view(id: &str, texts: &Translator) -> laravel::Result<Option<OrderView>> {
    let Some(stored) = detail(id, &None).await? else {
        return Ok(None);
    };
    let money = OrderMoney::load().await?;
    let order = &stored.order;
    let payment_key = order.payment_method.clone().unwrap_or_default();
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
    let figure = |code: &str| {
        stored
            .totals
            .iter()
            .find(|row| row.code == code)
            .and_then(|row| row.value.parse::<Decimal>().ok())
            .unwrap_or_else(|| Decimal::from(0))
    };
    let shown = |amount: &Decimal| money.shown(&order.currency, amount, true);
    let owed = figure("balance");
    Ok(Some(OrderView {
        id: order.id.clone(),
        store_id: order.store_id.clone(),
        customer_id: order.customer_id.clone(),
        created_at: order.created_at.chars().take(16).collect(),
        status: status(StatusTable::Order, order.status).await?,
        payment_status: status(StatusTable::Payment, order.payment_status).await?,
        shipping_status: status(StatusTable::Shipping, order.shipping_status).await?,
        currency: order.currency.clone(),
        items: items(&stored, &money),
        totals: totals(&stored, &money, texts),
        total: shown(&figure("total")),
        received: shown(&figure("received")),
        balance: shown(&owed),
        address: address(&stored),
        payment_method: method_title(&payment_key, &store, texts).await?,
        shipping_method: shipping_title(id, order.shipping_method.as_deref()).await?,
        comment: order.comment.clone().unwrap_or_default(),
        tracking: tracking(id).await?,
        owed,
        payment_key,
    }))
}

/// Status `id` of `table`; its number when the row is gone.
async fn status(table: StatusTable, id: i32) -> laravel::Result<StatusView> {
    let name = statuses(table)
        .await?
        .into_iter()
        .find(|(known, _)| *known == id)
        .map_or_else(|| id.to_string(), |(_, name)| name);
    Ok(StatusView { id, name })
}

/// The lines, prices with the currency.
fn items(stored: &OrderDetail, money: &OrderMoney) -> Vec<OrderItem> {
    let code = &stored.order.currency;
    let shown = |raw: &str, plain: &str| {
        raw.parse::<Decimal>()
            .map_or_else(|_| plain.to_string(), |amount| money.shown(code, &amount, true))
    };
    stored
        .lines
        .iter()
        .map(|line| OrderItem {
            id: line.product_id.clone(),
            sku: line.sku.clone(),
            name: line.name.clone(),
            qty: line.qty.clone(),
            price: shown(&line.price_value, &line.price),
            unit_price: line
                .price_value
                .parse::<Decimal>()
                .map_or_else(|_| line.price_value.clone(), |amount| money.number(code, &amount)),
            subtotal: shown(&line.amount_value, &line.total_price),
            options: line
                .attributes
                .iter()
                .cloned()
                .map(|option| OrderOption {
                    group: option.group,
                    value: option.value,
                    add_price: option.add_price.map(|plain| {
                        option
                            .add_price_value
                            .map_or_else(|| plain.clone(), |value| shown(&value, &plain))
                    }),
                    slug: option.slug,
                })
                .collect(),
        })
        .collect()
}

/// The figures a customer reads: rows that are zero say nothing and are left out, except the goods, the delivery and the
/// total.
fn totals(stored: &OrderDetail, money: &OrderMoney, texts: &Translator) -> Vec<TotalRow> {
    let zero = Decimal::from(0);
    stored
        .totals
        .iter()
        .filter(|row| !matches!(row.code.as_str(), "received" | "balance"))
        .filter_map(|row| {
            let amount = row.value.parse::<Decimal>().ok()?;
            if amount == zero && !matches!(row.code.as_str(), "subtotal" | "shipping" | "total") {
                return None;
            }
            let text = money.shown(&stored.order.currency, &amount, true);
            Some(TotalRow {
                code: row.code.clone(),
                title: texts.get(&format!("order.totals.{}", row.code), &[]),
                value: money.number(&stored.order.currency, &amount),
                text: if row.code == "discount" {
                    format!("-{text}")
                } else {
                    text
                },
            })
        })
        .collect()
}

/// An address on one line: the parts from the widest to the narrowest, empty ones left out — the same order everywhere
/// a customer or the shop reads an address.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub fn address_line<'a>(part: impl Fn(&str) -> Option<&'a str>) -> String {
    let parts = [
        "city", "district", "ward", "address1", "address2", "address3", "postcode", "country",
    ];
    let line: Vec<&str> = parts
        .into_iter()
        .filter_map(part)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    line.join(", ")
}

/// Where the order goes.
fn address(stored: &OrderDetail) -> OrderAddress {
    let order = &stored.order;
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    let text_line = address_line(|part| {
        match part {
            "city" => &order.city,
            "district" => &order.district,
            "ward" => &order.ward,
            "address1" => &order.address1,
            "address2" => &order.address2,
            "address3" => &order.address3,
            "postcode" => &order.postcode,
            _ => &order.country,
        }
        .as_deref()
    });
    OrderAddress {
        name: format!("{} {}", order.first_name, text(&order.last_name))
            .trim()
            .to_string(),
        phone: text(&order.phone),
        email: text(&order.email),
        company: text(&order.company),
        text: text_line,
    }
}

/// Name of payment method `key` for `store`: its gateway's, the key when the gateway is gone.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-payment-note
pub async fn method_title(key: &str, store: &StoreId, texts: &Translator) -> laravel::Result<String> {
    if key.is_empty() {
        return Ok(String::new());
    }
    let context = PaymentContext::load().await?;
    Ok(context
        .gateways
        .find(key, store, &context.snapshot)
        .map_or_else(|| key.to_string(), |entry| texts.get(&entry.label_key, &[])))
}

/// Name of the delivery service of order `id`: the chosen rate's, else the method's key.
async fn shipping_title(id: &str, method: Option<&str>) -> laravel::Result<String> {
    let rate = db::query!("SELECT COALESCE(shipping_rate, '') FROM gp247_shop_order WHERE id = {id}")
        .scalar::<String>()
        .await?
        .unwrap_or_default();
    Ok(RateSnapshot::from_json(&rate)
        .map(|rate| rate.title)
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| method.unwrap_or_default().to_string()))
}

/// Shipments of order `id` with a number to follow.
async fn tracking(id: &str) -> laravel::Result<Vec<Tracking>> {
    let mut rows = db::query!(
        "SELECT tracking_number AS code, COALESCE(tracking_url, '') AS url FROM gp247_shop_shipment
         WHERE order_id = {id} AND COALESCE(tracking_number, '') <> '' AND status <> 'cancelled' ORDER BY id"
    )
    .select_as::<Tracking>()
    .await?;
    for row in &mut rows {
        // WHY: the address comes from a carrier and becomes a link of the page.
        if !row.url.starts_with("https://") && !row.url.starts_with("http://") {
            row.url.clear();
        }
    }
    Ok(rows)
}
