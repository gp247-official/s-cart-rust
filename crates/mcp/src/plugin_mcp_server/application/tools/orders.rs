//! Orders.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-order-read
// @aidlc-story US-plugin-mcp-server-customer-read

use std::collections::BTreeMap;

use gp247_shop::shop_admin::application::order::queries::{StatusTable, statuses};
use gp247_shop::shop_admin::domain::order::status::is_locked;
use laravel::db::{self, col};
use laravel::numeric::Decimal;
use serde_json::{Value, json};

use super::{Told, number, paged};
use crate::plugin_mcp_server::application::caller::Caller;
use crate::plugin_mcp_server::application::plain::{LONG, SHORT, plain};
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};
use crate::plugin_mcp_server::domain::mask::Mask;

/// Columns orders are sorted by.
pub const SORTS: [&str; 4] = ["created_at", "total", "id", "status"];
/// Most payments and history lines told.
const MOST_LINES: i64 = 200;
const TABLE: &str = "gp247_shop_order";

/// Names of the statuses by id.
pub(super) struct StatusNames([BTreeMap<i32, String>; 3]);

impl StatusNames {
    /// Reads them.
    pub(super) async fn load() -> laravel::Result<Self> {
        let mut names = [BTreeMap::new(), BTreeMap::new(), BTreeMap::new()];
        for (place, table) in [StatusTable::Order, StatusTable::Payment, StatusTable::Shipping]
            .into_iter()
            .enumerate()
        {
            names[place] = statuses(table).await?.into_iter().collect();
        }
        Ok(Self(names))
    }

    /// Those of `table`.
    fn of(&self, table: StatusTable) -> &BTreeMap<i32, String> {
        match table {
            StatusTable::Order => &self.0[0],
            StatusTable::Payment => &self.0[1],
            StatusTable::Shipping => &self.0[2],
        }
    }

    /// Whether `table` has the status `id`.
    pub(super) fn has(&self, table: StatusTable, id: i32) -> bool {
        self.of(table).contains_key(&id)
    }

    /// The status `id` of `table` with its name.
    pub(super) fn told(&self, table: StatusTable, id: i32) -> Value {
        json!({ "id": id, "name": self.of(table).get(&id).map(String::as_str).unwrap_or_default() })
    }
}

/// An order of a list.
#[derive(Debug, db::FromRow)]
struct Order {
    id: String,
    created: Option<String>,
    status: i32,
    payment_status: i32,
    shipping_status: i32,
    first_name: String,
    last_name: Option<String>,
    email: Option<String>,
    total: Option<Decimal>,
    currency: String,
    store_id: Option<String>,
}

impl Order {
    /// Who ordered.
    fn buyer(&self) -> String {
        [Some(self.first_name.as_str()), self.last_name.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_owned()
    }

    fn told(&self, names: &StatusNames, mask: Mask) -> Value {
        json!({
            "id": self.id,
            "created_at": self.created,
            "status": names.told(StatusTable::Order, self.status),
            "payment_status": names.told(StatusTable::Payment, self.payment_status),
            "shipping_status": names.told(StatusTable::Shipping, self.shipping_status),
            "customer_name": self.buyer(),
            "email": mask.email(self.email.as_deref()),
            "total": number(self.total.as_ref()),
            "currency": self.currency,
            "store_id": self.store_id.as_deref().unwrap_or("1"),
        })
    }
}

/// The orders of the caller's store.
fn orders(caller: &Caller) -> db::Builder {
    let rows = db::table(TABLE)
        .select([
            "id",
            "status",
            "payment_status",
            "shipping_status",
            "first_name",
            "last_name",
            "email",
            "total",
            "currency",
            "store_id",
        ])
        .add_select([db::raw!("to_char(created_at, 'YYYY-MM-DD HH24:MI:SS')").alias("created")]);
    match caller.only_store() {
        Some(store) => rows.filter(col("store_id").eq(store.as_str())),
        None => rows,
    }
}

/// Orders matching what was asked.
///
/// # Errors
///
/// A parameter that cannot be meant; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-order-read
pub async fn search(caller: &Caller, sent: &Arguments) -> Told {
    let (page, size) = sent.page()?;
    let sort = sent.choice("sort", &SORTS)?.unwrap_or("created_at");
    let rising = sent.choice("direction", &["asc", "desc"])? == Some("asc");
    let mut rows = orders(caller);
    for column in ["status", "payment_status", "shipping_status"] {
        if let Some(id) = sent.whole(column, 0, i64::from(i32::MAX))? {
            rows = rows.filter(col(column).eq(id));
        }
    }
    if let Some(from) = sent.day("from")? {
        let from = from.to_string();
        rows = rows.filter(db::raw!("created_at >= {from}::text::date"));
    }
    if let Some(to) = sent.day("to")? {
        let to = to.to_string();
        rows = rows.filter(db::raw!("created_at < {to}::text::date + 1"));
    }
    if let Some(keyword) = sent.text("keyword", 100)? {
        let named = col("id").contains(&keyword)
            | col("first_name").contains(&keyword)
            | col("last_name").contains(&keyword)
            | db::Expr::from(db::raw!("concat_ws(' ', first_name, last_name)")).contains(&keyword);
        // WHY the whole address unless contacts are shown: a part of it that matches would let an agent rebuild a hidden address
        // letter by letter.
        rows = rows.filter(if caller.mask().reveal {
            named | col("email").contains(&keyword)
        } else {
            named | db::Expr::from(db::raw!("lower(email)")).eq(keyword.to_lowercase())
        });
    }
    let order = if rising { col(sort).asc() } else { col(sort).desc() };
    let found = rows
        .order_by(order)
        .order_by(col("id").asc())
        .paginate::<Order>(size)
        .page(page)
        .await?;
    let (names, mask) = (StatusNames::load().await?, caller.mask());
    Ok(paged(found, |order| order.told(&names, mask)))
}

/// What one order has besides what a list tells.
#[derive(Debug, db::FromRow)]
struct Details {
    customer_id: String,
    phone: Option<String>,
    address1: Option<String>,
    address2: Option<String>,
    address3: Option<String>,
    postcode: Option<String>,
    ward: Option<String>,
    city: Option<String>,
    district: Option<String>,
    country: Option<String>,
    comment: Option<String>,
    payment_method: Option<String>,
    shipping_method: Option<String>,
    subtotal: Option<Decimal>,
    tax: Option<Decimal>,
    shipping: Option<Decimal>,
    discount: Option<Decimal>,
    other_fee: Option<Decimal>,
    received: Option<Decimal>,
    balance: Option<Decimal>,
}

#[derive(Debug, db::FromRow)]
struct Line {
    product_id: String,
    sku: String,
    name: String,
    attribute: Option<String>,
    qty: Decimal,
    price: Decimal,
    total_price: Decimal,
    tax: Decimal,
}

#[derive(Debug, db::FromRow)]
struct Step {
    at: String,
    status: i32,
    admin_id: String,
    customer_id: String,
    content: String,
}

#[derive(Debug, db::FromRow)]
struct Payment {
    kind: String,
    amount: Decimal,
    currency: Option<String>,
    method: Option<String>,
    paid_at: Option<String>,
}

/// One order.
///
/// # Errors
///
/// It is not there for the account; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-order-read
pub async fn get(caller: &Caller, sent: &Arguments) -> Told {
    let id = sent.needed("order_id", 64)?;
    let order: Option<Order> = orders(caller).filter(col("id").eq(id.as_str())).first().await?;
    let Some(order) = order else {
        return Err(Refusal::not_found().into());
    };
    let (names, mask) = (StatusNames::load().await?, caller.mask());
    let mut told = order.told(&names, mask);
    told["locked"] = json!(is_locked(order.status));
    let details = db::query!(
        "SELECT customer_id, phone, address1, address2, address3, postcode, ward, city, district, country, comment, payment_method,
                shipping_method, subtotal, tax, shipping, discount, other_fee, received, balance
         FROM gp247_shop_order WHERE id = {id}"
    )
    .select_one_as::<Details>()
    .await?
    .ok_or_else(Refusal::not_found)?;
    told["customer"] = json!({
        "id": details.customer_id,
        "name": order.buyer(),
        "email": mask.email(order.email.as_deref()),
        "phone": mask.phone(details.phone.as_deref()),
        "address1": mask.address(details.address1.as_deref()),
        "address2": mask.address(details.address2.as_deref()),
        "address3": mask.address(details.address3.as_deref()),
        "postcode": mask.address(details.postcode.as_deref()),
        "ward": details.ward.unwrap_or_default(),
        "city": details.city.unwrap_or_default(),
        "district": details.district.unwrap_or_default(),
        "country": details.country.unwrap_or_default(),
    });
    told["payment_method"] = json!(details.payment_method.unwrap_or_default());
    told["shipping_method"] = json!(details.shipping_method.unwrap_or_default());
    told["totals"] = json!({
        "subtotal": number(details.subtotal.as_ref()),
        "tax": number(details.tax.as_ref()),
        "shipping": number(details.shipping.as_ref()),
        "discount": number(details.discount.as_ref()),
        "other_fee": number(details.other_fee.as_ref()),
        "total": number(order.total.as_ref()),
        "received": number(details.received.as_ref()),
        "balance": number(details.balance.as_ref()),
    });
    told["lines"] = json!(lines(&id).await?);
    told["history"] = json!(history(&id, mask).await?);
    told["payments"] = json!(payments(&id).await?);
    told["untrusted_text"] =
        json!({ "comment": mask.text(plain(details.comment.as_deref().unwrap_or_default(), LONG)) });
    Ok(told)
}

/// What was ordered.
async fn lines(id: &str) -> laravel::Result<Vec<Value>> {
    let lines = db::query!(
        "SELECT product_id, sku, name, attribute, qty, price, total_price, tax FROM gp247_shop_order_detail
         WHERE order_id = {id} ORDER BY created_at, id"
    )
    .select_as::<Line>()
    .await?;
    Ok(lines
        .into_iter()
        .map(|line| {
            json!({
                "product_id": line.product_id,
                "sku": line.sku,
                "name": line.name,
                "attribute": plain(line.attribute.as_deref().unwrap_or_default(), SHORT),
                "qty": number(Some(&line.qty)),
                "price": number(Some(&line.price)),
                "total_price": number(Some(&line.total_price)),
                "tax": number(Some(&line.tax)),
            })
        })
        .collect())
}

/// What happened to it, oldest first.
async fn history(id: &str, mask: Mask) -> laravel::Result<Vec<Value>> {
    let steps = db::query!(
        "SELECT to_char(add_date, 'YYYY-MM-DD HH24:MI:SS') AS at, order_status_id AS status, admin_id, customer_id, content
         FROM (SELECT * FROM gp247_shop_order_history WHERE order_id = {id} ORDER BY add_date DESC, id DESC LIMIT {MOST_LINES}) h
         ORDER BY add_date, id"
    )
    .select_as::<Step>()
    .await?;
    let somebody = |id: &str| !matches!(id, "" | "0");
    Ok(steps
        .into_iter()
        .map(|step| {
            let by = if somebody(&step.admin_id) {
                "admin"
            } else if somebody(&step.customer_id) {
                "customer"
            } else {
                "system"
            };
            let note = mask.history(&step.content, plain(&step.content, SHORT));
            json!({ "date": step.at, "status": step.status, "by": by, "note": note })
        })
        .collect())
}

/// Money that came in and went back, as positive amounts.
async fn payments(id: &str) -> laravel::Result<Vec<Value>> {
    let payments = db::query!(
        "SELECT type AS kind, amount, currency, method, to_char(paid_at, 'YYYY-MM-DD HH24:MI:SS') AS paid_at
         FROM gp247_shop_order_transaction WHERE order_id = {id} AND deleted_at IS NULL
         ORDER BY paid_at NULLS LAST, created_at, id LIMIT {MOST_LINES}"
    )
    .select_as::<Payment>()
    .await?;
    Ok(payments
        .into_iter()
        .map(|payment| {
            json!({
                "type": payment.kind,
                "amount": number(Some(&payment.amount)),
                "currency": payment.currency,
                "method": payment.method.unwrap_or_default(),
                "paid_at": payment.paid_at,
            })
        })
        .collect())
}
