//! What the order screens read (US-SADM-003): the list in the administrator's stores, one order with its lines,
//! totals, payments, history and side-effect warnings — amounts in the order's own currency, never converted again
//! (US-SADM-order-currency-display).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-order-currency-display
// @aidlc-story US-SADM-order-attribute-display
// @aidlc-story US-SADM-order-attribute-slug
// @aidlc-adr ADR-shop-admin-order-screen-composition

use std::collections::{BTreeMap, BTreeSet, HashMap};

use gp247_core::admin_shell::domain::list_query::{ListColumn, ListParams, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::money::Currency;
use laravel::db::{self, col};
use laravel::numeric::Decimal;
use laravel::pagination::Paginator;
use serde::Serialize;

use crate::shop_admin::application::records::{StoreFilter, ordered, scoped};
use crate::shop_admin::domain::order::attributes::{OptionView, decode, view};
use crate::shop_admin::domain::order::status::is_locked;
use crate::storefront::application::display_currency::{active_currencies, inactive_currencies};

/// Columns of the list (S-Cart PHP sorts by id, total, status and creation; newest first by default).
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "id",
        label: "order.id",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "first_name",
        label: "order.customer",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "email",
        label: "order.email",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "total",
        label: "order.total",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "payment_status",
        label: "order.payment_status",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "shipping_status",
        label: "order.shipping_status",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "admin.order.status",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "created_at",
        label: "admin.order.created_at",
        sortable: true,
        searchable: false,
    },
];

/// The order list.
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "created_at",
    default_dir: SortDir::Desc,
};

/// Filters of the list besides the keyword.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListFilters {
    /// Order status id.
    pub status: Option<i32>,
    /// Created on or after (`YYYY-MM-DD`).
    pub from: Option<String>,
    /// Created on or before (`YYYY-MM-DD`).
    pub to: Option<String>,
}

/// An order of the list as read.
#[derive(Debug, Clone, PartialEq, Eq, db::FromRow)]
struct ListedOrder {
    id: String,
    name: String,
    email: Option<String>,
    address: String,
    total: Decimal,
    currency: String,
    payment_status: i32,
    shipping_status: i32,
    status: i32,
    store_id: String,
    /// WHY not `created_at`: the list would then be sorted by this text, for which no index exists.
    created_text: String,
}

impl ListedOrder {
    /// The order as a list shows it, its total in its own currency.
    fn shown(self, money: &OrderMoney) -> OrderRow {
        OrderRow {
            total: money.shown(&self.currency, &self.total, true),
            id: self.id,
            name: self.name,
            email: self.email,
            address: self.address,
            currency: self.currency,
            payment_status: self.payment_status,
            shipping_status: self.shipping_status,
            status: self.status,
            store_id: self.store_id,
            created_at: self.created_text,
        }
    }
}

/// An order of the list.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderRow {
    /// Order id.
    pub id: String,
    /// First and last name.
    pub name: String,
    /// Email.
    pub email: Option<String>,
    /// Address parts joined.
    pub address: String,
    /// Total shown in the order currency, with its symbol.
    pub total: String,
    /// Order currency.
    pub currency: String,
    /// Payment status id.
    pub payment_status: i32,
    /// Shipping status id.
    pub shipping_status: i32,
    /// Order status id.
    pub status: i32,
    /// Store id.
    pub store_id: String,
    /// Created at, `YYYY-MM-DD HH:MM:SS`.
    pub created_at: String,
}

/// The orders of a list page.
fn matching(query: &ListQuery, filter: &StoreFilter, filters: &ListFilters) -> db::Builder {
    let rows = scoped(
        db::table("gp247_shop_order")
            .select(["id", "email", "currency", "payment_status", "shipping_status", "status"])
            .add_select([
            db::raw!("trim(concat_ws(' ', first_name, last_name))").alias("name"),
            db::raw!(
                "trim(concat_ws(', ', NULLIF(city, ''), NULLIF(district, ''), NULLIF(ward, ''), NULLIF(address1, ''), NULLIF(address2, ''), NULLIF(address3, '')))"
            )
            .alias("address"),
            db::raw!("COALESCE(total, 0)").alias("total"),
            db::raw!("COALESCE(store_id, '1')").alias("store_id"),
            db::raw!("COALESCE(to_char(created_at, 'YYYY-MM-DD HH24:MI:SS'), '')").alias("created_text"),
        ]),
        "store_id",
        filter,
    );
    let searched = ["id", "email", "first_name", "last_name"];
    rows.filter(db::any_present(
        searched.map(|column| col(column).contains_if_some(&query.keyword)),
    ))
    .filter(col("status").eq_if_some(filters.status))
    .when_some(filters.from.clone(), |rows, from| {
        rows.filter(db::raw!("created_at >= CAST({from} AS date)"))
    })
    .when_some(filters.to.clone(), |rows, to| {
        rows.filter(db::raw!("created_at < CAST({to} AS date) + 1"))
    })
}

/// A page of orders, totals shown in each order's currency.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-currency-display
pub async fn list(
    query: &ListQuery,
    filter: &StoreFilter,
    filters: &ListFilters,
) -> laravel::Result<Paginator<OrderRow>> {
    let page = ordered(matching(query, filter, filters), query, "id")
        .paginate::<ListedOrder>(query.per_page)
        .page(query.page)
        .await?;
    let money = OrderMoney::load().await?;
    Ok(page.map(|order| order.shown(&money)))
}

/// The newest `limit` orders.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
pub async fn newest(filter: &StoreFilter, limit: u64) -> laravel::Result<Vec<OrderRow>> {
    let query = LIST.resolve(&ListParams::default());
    let rows: Vec<ListedOrder> = ordered(matching(&query, filter, &ListFilters::default()), &query, "id")
        .limit(limit)
        .get::<ListedOrder>()
        .await?;
    let money = OrderMoney::load().await?;
    Ok(rows.into_iter().map(|order| order.shown(&money)).collect())
}

/// Formats amounts in an order's currency.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-currency-display
pub struct OrderMoney {
    currencies: HashMap<String, Currency>,
    active: BTreeSet<String>,
    fallback: Option<Currency>,
}

impl OrderMoney {
    /// Every currency: an order keeps its own even when the shop switched it off since; one in an unknown or empty
    /// currency (older orders) shows in the base one.
    ///
    /// # Errors
    ///
    /// Database or cache failures.
    pub async fn load() -> laravel::Result<Self> {
        let all = active_currencies().await?;
        let fallback = all.iter().find(|c| c.is_base).or_else(|| all.first()).cloned();
        let active = all.iter().map(|c| c.code.as_str().to_string()).collect();
        let off = inactive_currencies().await?;
        Ok(Self {
            active,
            currencies: off
                .into_iter()
                .chain(all)
                .map(|c| (c.code.as_str().to_string(), c))
                .collect(),
            fallback,
        })
    }

    /// `amount` of currency `code` as a plain number with every decimal of the currency (`13.00`, `75000`).
    pub fn number(&self, code: &str, amount: &Decimal) -> String {
        self.currencies
            .get(&code.to_uppercase())
            .or(self.fallback.as_ref())
            .map_or_else(
                || amount.to_string(),
                |currency| gp247_core::kernel::round_half_away(amount, u32::from(currency.precision)).to_string(),
            )
    }

    /// `amount` of currency `code`, rounded to its precision, with the symbol when `symbol` (list) or bare (detail).
    pub fn shown(&self, code: &str, amount: &Decimal, symbol: bool) -> String {
        let Some(currency) = self.currencies.get(&code.to_uppercase()).or(self.fallback.as_ref()) else {
            return amount.to_string();
        };
        if symbol {
            currency.format_converted(amount, false)
        } else {
            gp247_core::kernel::money::format_number(amount, currency.precision, &currency.thousands)
        }
    }

    /// `amount` of the currency the shop keeps its books in, with its symbol.
    pub fn in_base(&self, amount: &Decimal) -> String {
        self.fallback.as_ref().map_or_else(
            || amount.to_string(),
            |currency| currency.format_converted(amount, false),
        )
    }

    /// Whether currency `code` is an active currency.
    pub fn knows(&self, code: &str) -> bool {
        self.active.contains(&code.to_uppercase())
    }

    /// Whether `code` is the currency the shop keeps its books in.
    pub fn is_base(&self, code: &str) -> bool {
        self.currencies.get(&code.to_uppercase()).is_some_and(|c| c.is_base)
    }

    /// Decimal places of currency `code`.
    pub fn precision(&self, code: &str) -> u8 {
        self.currencies
            .get(&code.to_uppercase())
            .or(self.fallback.as_ref())
            .map_or(2, |c| c.precision)
    }
}

/// The order header as the detail screen shows it.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct OrderHeader {
    /// Order id.
    pub id: String,
    /// Store id.
    pub store_id: String,
    /// Customer id (`0` for a guest).
    pub customer_id: String,
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: Option<String>,
    /// Email (read-only).
    pub email: Option<String>,
    /// Phone.
    pub phone: Option<String>,
    /// Company.
    pub company: Option<String>,
    /// City.
    pub city: Option<String>,
    /// District.
    pub district: Option<String>,
    /// Ward.
    pub ward: Option<String>,
    /// Address line 1.
    pub address1: Option<String>,
    /// Address line 2.
    pub address2: Option<String>,
    /// Address line 3.
    pub address3: Option<String>,
    /// Postcode.
    pub postcode: Option<String>,
    /// Country code.
    pub country: Option<String>,
    /// Customer comment.
    pub comment: Option<String>,
    /// Payment method key.
    pub payment_method: Option<String>,
    /// Shipping method key.
    pub shipping_method: Option<String>,
    /// Order currency.
    pub currency: String,
    /// Exchange rate, as stored.
    pub exchange_rate: String,
    /// Order status.
    pub status: i32,
    /// Payment status (read-only, derived from money).
    pub payment_status: i32,
    /// Shipping status.
    pub shipping_status: i32,
    /// Stored address codes (read by the address block, not sent).
    #[serde(skip)]
    pub address_meta: Option<String>,
    /// Channel (`import` for imported orders).
    pub channel: Option<String>,
    /// Created at.
    pub created_at: String,
}

/// A line of the order.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-attribute-display
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineView {
    /// Line id.
    pub id: String,
    /// Product id.
    pub product_id: String,
    /// Name.
    pub name: String,
    /// SKU.
    pub sku: String,
    /// Main picture of the product as it is now; `None` without one or once the product is deleted.
    pub image: Option<String>,
    /// Quantity.
    pub qty: String,
    /// Unit price shown.
    pub price: String,
    /// Line amount shown.
    pub total_price: String,
    /// Tax amount shown.
    pub tax: String,
    /// Raw unit price (form value).
    pub price_value: String,
    /// Raw line amount.
    pub amount_value: String,
    /// Raw tax amount (form value).
    pub tax_value: String,
    /// Chosen options.
    pub attributes: Vec<OptionView>,
    /// Name of the option chosen in each attribute group (form values).
    pub options: BTreeMap<String, String>,
}

/// A money figure of the order: code, label key, amount shown.
///
/// AI-DLC: unit shop-admin · story US-SADM-money-sign-convention
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotalView {
    /// `subtotal`, `tax`, `shipping`, `discount`, `other_fee`, `total`, `received`, `balance`.
    pub code: String,
    /// Amount shown (magnitude; the screen draws the minus of a discount).
    pub amount: String,
    /// Raw amount (form value).
    pub value: String,
}

/// A payment or refund of the ledger.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerView {
    /// `payment` or `refund`.
    pub kind: String,
    /// Amount shown.
    pub amount: String,
    /// Method key (empty: by hand).
    pub method: String,
    /// Gateway transaction id.
    pub reference: String,
    /// Paid at, `YYYY-MM-DD HH:MM`.
    pub paid_at: String,
    /// Note.
    pub note: String,
}

/// A history line.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    /// Content (values typed by people are escaped; only `<b>` is rendered).
    pub content: String,
    /// Administrator name, or empty.
    pub actor: String,
    /// When, `YYYY-MM-DD HH:MM:SS`.
    pub at: String,
}

/// One order as the detail screen shows it.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetail {
    /// Header.
    pub order: OrderHeader,
    /// The order is finalized (content read-only).
    pub locked: bool,
    /// Lines.
    pub lines: Vec<LineView>,
    /// Money figures.
    pub totals: Vec<TotalView>,
    /// Ledger, newest first.
    pub ledger: Vec<LedgerView>,
    /// History, newest first.
    pub history: Vec<HistoryView>,
}

/// Order `id` when the administrator may see it.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn detail(id: &str, filter: &StoreFilter) -> laravel::Result<Option<OrderDetail>> {
    let store = filter.as_ref().map(|s| s.as_str().to_string());
    let header = db::query!(
        "SELECT id, COALESCE(store_id, '1') AS store_id, customer_id, first_name, last_name, email, phone, company, city,
                district, ward, address1, address2, address3, postcode, country, comment, payment_method, shipping_method,
                currency, COALESCE(exchange_rate, 1)::text AS exchange_rate, status, payment_status, shipping_status,
                address_meta, channel, COALESCE(to_char(created_at, 'YYYY-MM-DD HH24:MI:SS'), '') AS created_at
         FROM gp247_shop_order WHERE id = {id} AND ({store}::text IS NULL OR store_id = {store}::text)"
    )
    .select_as::<OrderHeader>()
    .await?
    .into_iter()
    .next();
    let Some(order) = header else {
        return Ok(None);
    };
    let money = OrderMoney::load().await?;
    let code = order.currency.clone();
    let lines = lines_of(id, &money, &code).await?;
    let totals = totals_of(id, &money, &code).await?;
    let ledger = ledger_of(id, &money, &code).await?;
    let history = db::query!(
        "SELECT h.content, COALESCE(u.name, '') AS actor, to_char(h.add_date, 'YYYY-MM-DD HH24:MI:SS') AS at
         FROM gp247_shop_order_history h LEFT JOIN gp247_admin_user u ON u.id = h.admin_id
         WHERE h.order_id = {id} ORDER BY h.add_date DESC, h.id DESC"
    )
    .select_as::<HistoryView>()
    .await?;
    Ok(Some(OrderDetail {
        locked: is_locked(order.status),
        order,
        lines,
        totals,
        ledger,
        history,
    }))
}

/// Lines of order `id` with their options.
async fn lines_of(id: &str, money: &OrderMoney, code: &str) -> laravel::Result<Vec<LineView>> {
    #[derive(db::FromRow)]
    struct Row {
        id: String,
        product_id: String,
        name: String,
        sku: String,
        image: Option<String>,
        qty: Decimal,
        price: Decimal,
        total_price: Decimal,
        tax: Decimal,
        attribute: Option<String>,
    }
    let rows = db::query!(
        "SELECT line.id, line.product_id, line.name, line.sku, NULLIF(product.image, '') AS image, line.qty, line.price,
                line.total_price, line.tax, line.attribute
         FROM gp247_shop_order_detail line
         LEFT JOIN gp247_shop_product product ON product.id = line.product_id
         WHERE line.order_id = {id} ORDER BY line.created_at, line.id"
    )
    .select_as::<Row>()
    .await?;
    let groups: HashMap<String, String> = db::query!("SELECT id::text, name FROM gp247_shop_attribute_group")
        .select_as::<(String, String)>()
        .await?
        .into_iter()
        .collect();
    Ok(rows
        .into_iter()
        .map(|r| LineView {
            attributes: view(r.attribute.as_deref(), &groups, |price| money.shown(code, price, false)),
            options: decode(r.attribute.as_deref())
                .into_iter()
                .map(|o| (o.group_id, o.name))
                .collect(),
            price: money.shown(code, &r.price, false),
            total_price: money.shown(code, &r.total_price, false),
            tax: money.shown(code, &r.tax, false),
            price_value: r.price.normalized().to_string(),
            amount_value: r.total_price.normalized().to_string(),
            tax_value: r.tax.normalized().to_string(),
            qty: r.qty.normalized().to_string(),
            id: r.id,
            product_id: r.product_id,
            name: r.name,
            sku: r.sku,
            image: r.image,
        })
        .collect())
}

/// Money figures of order `id`: the document rows, then received and balance.
async fn totals_of(id: &str, money: &OrderMoney, code: &str) -> laravel::Result<Vec<TotalView>> {
    #[derive(db::FromRow)]
    struct Figures {
        subtotal: Decimal,
        tax: Decimal,
        shipping: Decimal,
        discount: Decimal,
        other_fee: Decimal,
        total: Decimal,
        received: Decimal,
        balance: Decimal,
    }
    let f = db::query!(
        "SELECT COALESCE(subtotal, 0) AS subtotal, COALESCE(tax, 0) AS tax, COALESCE(shipping, 0) AS shipping,
                COALESCE(discount, 0) AS discount, COALESCE(other_fee, 0) AS other_fee, COALESCE(total, 0) AS total,
                COALESCE(received, 0) AS received, COALESCE(balance, 0) AS balance
         FROM gp247_shop_order WHERE id = {id}"
    )
    .select_as::<Figures>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    Ok([
        ("subtotal", f.subtotal),
        ("tax", f.tax),
        ("shipping", f.shipping),
        ("discount", f.discount),
        ("other_fee", f.other_fee),
        ("total", f.total),
        ("received", f.received),
        ("balance", f.balance),
    ]
    .into_iter()
    .map(|(c, amount)| TotalView {
        code: c.to_string(),
        amount: money.shown(code, &amount, false),
        value: amount.normalized().to_string(),
    })
    .collect())
}

/// Ledger lines of order `id`, newest first (soft-deleted lines left out).
async fn ledger_of(id: &str, money: &OrderMoney, code: &str) -> laravel::Result<Vec<LedgerView>> {
    #[derive(db::FromRow)]
    struct Row {
        kind: String,
        amount: Decimal,
        method: String,
        reference: String,
        paid_at: String,
        note: String,
    }
    Ok(db::query!(
        "SELECT type AS kind, amount, COALESCE(method, '') AS method, COALESCE(gateway_transaction_id, '') AS reference,
                COALESCE(to_char(paid_at, 'YYYY-MM-DD HH24:MI'), '') AS paid_at, COALESCE(note, '') AS note
         FROM gp247_shop_order_transaction WHERE order_id = {id} AND deleted_at IS NULL
         ORDER BY paid_at DESC NULLS LAST, created_at DESC"
    )
    .select_as::<Row>()
    .await?
    .into_iter()
    .map(|r| LedgerView {
        amount: money.shown(code, &r.amount, false),
        kind: r.kind,
        method: r.method,
        reference: r.reference,
        paid_at: r.paid_at,
        note: r.note,
    })
    .collect())
}

/// `(id, name)` of a status table: `order`, `payment` or `shipping`.
///
/// # Errors
///
/// Database failures.
pub async fn statuses(table: StatusTable) -> laravel::Result<Vec<(i32, String)>> {
    match table {
        StatusTable::Order => {
            db::query!("SELECT id, name FROM gp247_shop_order_status ORDER BY id")
                .select_as()
                .await
        }
        StatusTable::Payment => {
            db::query!("SELECT id, name FROM gp247_shop_payment_status ORDER BY id")
                .select_as()
                .await
        }
        StatusTable::Shipping => {
            db::query!("SELECT id, name FROM gp247_shop_shipping_status ORDER BY id")
                .select_as()
                .await
        }
    }
}

/// The three status tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTable {
    /// `gp247_shop_order_status`.
    Order,
    /// `gp247_shop_payment_status`.
    Payment,
    /// `gp247_shop_shipping_status`.
    Shipping,
}
