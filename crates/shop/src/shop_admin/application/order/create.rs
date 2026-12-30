//! An order created on the admin screen (S-Cart PHP `AdminOrderController::postCreate`, ADR-shop-admin-order-service-layer
//! decision 3): in one transaction the order, its lines with the options rebuilt from the product, the stock taken once
//! (nothing when created canceled — DO5), the money computed by the shared rules, what was received written to the
//! ledger, and a "New order" history line. Every line is checked (DO4); no mail and no settlement hook, as in PHP.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-create-line-normalization
// @aidlc-story US-SADM-order-line-integrity
// @aidlc-story US-SADM-order-stock-parity
// @aidlc-story US-SADM-order-create-stock-feedback
// @aidlc-story US-SADM-order-item-attribute-select
// @aidlc-story US-SADM-address-city-district
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-order-service-layer
// @aidlc-adr ADR-shop-admin-order-php-deviations

use std::collections::BTreeMap;

use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use laravel::db;
use laravel::numeric::Decimal;

use super::edit::HEADER_FIELDS;
use super::ledger::{Entry, Source, record};
use super::queries::OrderMoney;
use super::record::{admin_of, order_status_exists};
use super::settings::OrderSettings;
use super::write::{OrderDraft, Origin, WriteRefusal, Written, write_order};
use crate::compat_foundation::domain::stock_policy::SaleSettings;
use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::{apply_to, field_set};
use crate::shop_address::domain::field::{Context, RuleViolation};
pub use crate::shop_address::domain::resolution::META_COLUMN as ADDRESS_META;
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_admin::domain::order::attributes::{ProductOption, choose, encode};
use crate::shop_admin::domain::order::ledger::EntryKind;
use crate::shop_admin::domain::order::lines::{LineProblem, MAX_ORDER_AMOUNT, OrderLine};
use crate::shop_admin::domain::order::money::{FeeProblem, check_fee, places_of};
use crate::shop_admin::domain::problems::{CatalogRule, optional_email};

/// Most lines of one order.
pub const MAX_LINES: usize = 200;

/// Why a field was refused.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-line-integrity
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// A rule shared with the catalog forms (its message exists in every language).
    Rule(CatalogRule),
    /// A translation key.
    Key(&'static str),
    /// A text already translated (the address provider's).
    Text(String),
    /// More than the shop has in stock.
    OverStock {
        /// SKU of the line.
        sku: String,
        /// Quantity asked for.
        qty: String,
    },
}

/// A refused field of an order form.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-line-integrity
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Field as the form posts it (`lines.2.qty`…).
    pub field: String,
    /// Why.
    pub reason: Reason,
}

impl Problem {
    /// `field` refused by `rule`.
    pub fn rule(field: impl Into<String>, rule: CatalogRule) -> Self {
        Self {
            field: field.into(),
            reason: Reason::Rule(rule),
        }
    }

    /// `field` refused with the message of `key`.
    pub fn key(field: impl Into<String>, key: &'static str) -> Self {
        Self {
            field: field.into(),
            reason: Reason::Key(key),
        }
    }

    /// `field` refused with `text`.
    pub fn text(field: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reason: Reason::Text(text.into()),
        }
    }

    /// The quantity at `field` of product `sku` is more than the stock.
    pub fn over_stock(field: impl Into<String>, sku: &str, qty: &Decimal) -> Self {
        Self {
            field: field.into(),
            reason: Reason::OverStock {
                sku: sku.to_string(),
                qty: qty.normalized().to_string(),
            },
        }
    }

    /// A refused line, its field under `prefix` (`lines.2.`).
    pub fn line(prefix: &str, problem: LineProblem, decimals: bool) -> Self {
        let min = |min: &str| CatalogRule::BelowMinimum { min: min.into() };
        let rule = match problem {
            LineProblem::ProductMissing | LineProblem::NameMissing => CatalogRule::Required,
            LineProblem::QuantityInvalid => min(if decimals { "0.01" } else { "1" }),
            LineProblem::QuantityWhole => CatalogRule::NotInteger,
            LineProblem::PriceInvalid | LineProblem::TaxInvalid => min("0"),
            LineProblem::AmountTooLarge => CatalogRule::TooLarge,
        };
        Self::rule(format!("{prefix}{}", problem.field()), rule)
    }
}

/// The rule of a refused address or contact value.
fn rule_of(violation: &RuleViolation) -> CatalogRule {
    match violation {
        RuleViolation::Required => CatalogRule::Required,
        RuleViolation::TooLong { max } => CatalogRule::TooLong { max: *max },
        RuleViolation::TooShort { .. } | RuleViolation::NotAccepted => CatalogRule::NotAllowed,
    }
}

/// Whether `phone` has the shape S-Cart PHP accepts (`/^0[^0][0-9\-]{6,12}$/`).
pub fn phone_accepted(phone: &str) -> bool {
    let mut chars = phone.chars();
    let start = chars.next() == Some('0') && chars.next().is_some_and(|c| c != '0');
    let rest: Vec<char> = chars.collect();
    start && (6..=12).contains(&rest.len()) && rest.iter().all(|c| c.is_ascii_digit() || *c == '-')
}

/// A line of the create form.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-create-line-normalization
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLine {
    /// Product id.
    pub product_id: String,
    /// Quantity.
    pub qty: Decimal,
    /// Unit price the administrator set (options included).
    pub price: Decimal,
    /// Tax rate in percent the administrator set (prefilled with the product's — DO13).
    pub tax_rate: Decimal,
    /// Name; the product name when empty.
    pub name: Option<String>,
    /// Chosen option of each attribute group: group id → option name.
    pub options: BTreeMap<String, String>,
}

/// The create form.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewOrder {
    /// Customer id (`0` / empty: a guest).
    pub customer_id: Option<String>,
    /// Name, contact and address fields (`first_name`, `last_name`, `email`, `phone`, `company`, `city`, `district`,
    /// `ward`, `address1`–`address3`, `country`, `postcode`).
    pub contact: BTreeMap<String, String>,
    /// Comment.
    pub comment: Option<String>,
    /// Order status id.
    pub status: i32,
    /// Currency code.
    pub currency: String,
    /// Exchange rate of the currency.
    pub exchange_rate: Decimal,
    /// Payment method key.
    pub payment_method: Option<String>,
    /// Shipping method key.
    pub shipping_method: Option<String>,
    /// Shipping fee.
    pub shipping: Decimal,
    /// Discount (at most the goods).
    pub discount: Decimal,
    /// Money already received.
    pub received: Decimal,
    /// Lines.
    pub lines: Vec<NewLine>,
    /// One-time token of the form: posting it again answers the order it already created.
    pub token: Option<String>,
}

/// The new order.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    /// Order id.
    pub id: String,
    /// What was received was not recorded: its accounting period is closed.
    pub money_skipped: bool,
}

/// Contact fields kept on the order, with their longest length.
const CONTACT: [(&str, usize); 5] = [
    ("first_name", 100),
    ("last_name", 100),
    ("email", 150),
    ("phone", 20),
    ("company", 100),
];
/// Address columns of the order.
pub const ADDRESS: [&str; 8] = [
    "city", "district", "ward", "address1", "address2", "address3", "country", "postcode",
];

/// A product of the store as a line needs it.
#[derive(Debug, Clone, db::FromRow)]
struct ProductRow {
    id: String,
    sku: String,
    name: Option<String>,
    kind: i16,
}

/// Creates an order for `context.store`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn create_order(context: &WriteContext, input: &NewOrder) -> laravel::Result<Result<Created, Vec<Problem>>> {
    let mut problems = Vec::new();
    if !order_status_exists(input.status).await? {
        problems.push(Problem::key("status", OrderRule::UnknownStatus.key()));
    }
    let settings = OrderSettings::load(&context.store).await?;
    for (key, max) in CONTACT {
        let value = input.contact.get(key).map_or("", |v| v.trim());
        if value.is_empty() {
            if settings.requires(key) {
                problems.push(Problem::rule(key, CatalogRule::Required));
            }
        } else if value.chars().count() > max {
            problems.push(Problem::rule(key, CatalogRule::TooLong { max }));
        } else if key == "email"
            && let Err(rule) = optional_email(value, max)
        {
            problems.push(Problem::rule(key, rule));
        } else if key == "phone" && settings.shows(key) && !phone_accepted(value) {
            problems.push(Problem::key(key, "customer.phone_regex"));
        }
    }
    for (field, value, needed) in [
        ("payment_method", &input.payment_method, settings.needs_payment_method()),
        (
            "shipping_method",
            &input.shipping_method,
            settings.needs_shipping_method(),
        ),
    ] {
        if needed && value.as_deref().is_none_or(|v| v.trim().is_empty()) {
            problems.push(Problem::rule(field, CatalogRule::Required));
        }
    }
    if input.comment.as_deref().is_some_and(|c| c.chars().count() > 300) {
        problems.push(Problem::rule("comment", CatalogRule::TooLong { max: 300 }));
    }
    if let Some(customer) = chosen_customer(input)
        && !customer_in_store(customer, context).await?
    {
        problems.push(Problem::rule("customer_id", CatalogRule::Unknown));
    }
    let money = OrderMoney::load().await?;
    if !money.knows(&input.currency) {
        problems.push(Problem::rule("currency", CatalogRule::NotAllowed));
    }
    if !rate_accepted(&input.exchange_rate, money.is_base(&input.currency)) {
        problems.push(Problem::rule("exchange_rate", CatalogRule::NotAllowed));
    }
    let precision = money.precision(&input.currency);
    for (field, value) in [("shipping", &input.shipping), ("received", &input.received)] {
        // WHY `shipping` for both: what was received follows the same rule (not negative, decimals of the currency).
        if check_fee("shipping", value, &Decimal::from(0), precision).is_err() {
            problems.push(Problem::rule(field, CatalogRule::NotNumber));
        }
    }
    let address = address_of(context, &input.contact, None, &mut problems).await?;
    let lines = lines_of(context, input, &settings, &mut problems).await?;
    let subtotal = lines
        .iter()
        .fold(Decimal::from(0), |sum, line| sum + line.subtotal(places_of(precision)));
    match check_fee("discount", &input.discount, &subtotal, precision) {
        Ok(()) => {}
        Err(FeeProblem::DiscountOverSubtotal) => {
            problems.push(Problem::key("discount", "admin.order.discount_over_subtotal"))
        }
        Err(_) => problems.push(Problem::rule("discount", CatalogRule::NotNumber)),
    }
    if subtotal > Decimal::from(MAX_ORDER_AMOUNT) {
        problems.push(Problem::key("lines", OrderRule::AmountTooLarge.key()));
    }
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    write(context, input, &address, &lines, &settings.sale(), places_of(precision)).await
}

/// Whether `rate` can be the exchange rate of an order: above zero with at most the 6 decimals stored, 1 in the base
/// currency (a rate rounded to zero would turn the ledger's base amounts wrong).
pub fn rate_accepted(rate: &Decimal, base: bool) -> bool {
    *rate > Decimal::from(0) && rate.normalized().fractional_digit_count() <= 6 && (!base || *rate == Decimal::from(1))
}

/// The customer chosen on the form (`None`: a guest).
fn chosen_customer(input: &NewOrder) -> Option<&str> {
    input
        .customer_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty() && *id != "0")
}

/// Whether `customer` belongs to the store of the order.
async fn customer_in_store(customer: &str, context: &WriteContext) -> laravel::Result<bool> {
    let store = context.store.as_str();
    Ok(
        db::query!("SELECT 1 FROM gp247_shop_customer WHERE id = {customer} AND COALESCE(store_id, '1') = {store}")
            .scalar::<i32>()
            .await?
            .is_some(),
    )
}

/// Name, contact and address columns, the address checked and named by the address rules of the store (B9). With
/// `current` (an order being edited) an address left as it is is neither checked nor renamed, so an order placed before
/// the rules stays editable.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-address-city-district
pub async fn address_of(
    context: &WriteContext,
    contact: &BTreeMap<String, String>,
    current: Option<&BTreeMap<String, String>>,
    problems: &mut Vec<Problem>,
) -> laravel::Result<BTreeMap<String, Option<String>>> {
    let address = AddressContext::load(&context.store, current_locale()).await?;
    let typed: BTreeMap<String, String> = contact.iter().map(|(k, v)| (k.clone(), v.trim().to_string())).collect();
    let set = field_set(&address, typed.get("country").map(String::as_str), Context::AdminOrder).await?;
    if current.is_none() {
        for (field, rule) in &set.rules {
            // WHY: names and contact fields have their own rules above; the set only decides the address columns.
            if ADDRESS.contains(&field.as_str())
                && let Err(violation) = rule.check(typed.get(field).map(String::as_str))
            {
                problems.push(Problem::rule(field.clone(), rule_of(&violation)));
            }
        }
        // WHY besides the rules: they only cover the fields the shop shows, and every column has a length.
        for (field, max) in HEADER_FIELDS {
            if ADDRESS.contains(&field)
                && typed.get(field).is_some_and(|v| v.chars().count() > max)
                && !problems.iter().any(|p| p.field == field)
            {
                problems.push(Problem::rule(field, CatalogRule::TooLong { max }));
            }
        }
    }
    let mut data: BTreeMap<String, Option<String>> = CONTACT
        .iter()
        .map(|(k, _)| *k)
        .chain(ADDRESS)
        .map(|k| (k.to_string(), typed.get(k).filter(|v| !v.is_empty()).cloned()))
        .collect();
    if current.is_none() {
        data.insert(ADDRESS_META.into(), None);
    }
    match apply_to(&address, &set, &typed, data.clone(), current).await {
        Ok(named) => data = named,
        Err(errors) => problems.extend(errors.into_iter().map(|(field, message)| Problem::text(field, message))),
    }
    Ok(data)
}

/// The lines, each product of the store with its options rebuilt from the database.
async fn lines_of(
    context: &WriteContext,
    input: &NewOrder,
    settings: &OrderSettings,
    problems: &mut Vec<Problem>,
) -> laravel::Result<Vec<OrderLine>> {
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        problems.push(Problem::key("lines", "admin.order.no_product"));
        return Ok(Vec::new());
    }
    let decimals = settings.decimal_quantities();
    let store = context.store.as_str();
    let locale = current_locale();
    let lang = locale.as_str();
    let ids: Vec<String> = input.lines.iter().map(|l| l.product_id.trim().to_string()).collect();
    let products: BTreeMap<String, ProductRow> = db::query!(
        "SELECT p.id, p.sku, d.name, COALESCE(p.kind, 0) AS kind FROM gp247_shop_product p
         LEFT JOIN gp247_shop_product_description d ON d.product_id = p.id AND d.lang = {lang}
         WHERE p.id IN ({...ids}) AND p.store_id = {store}"
    )
    .select_as::<ProductRow>()
    .await?
    .into_iter()
    .map(|p| (p.id.clone(), p))
    .collect();
    let all_options = product_options(&ids).await?;
    let mut lines = Vec::with_capacity(input.lines.len());
    for (index, line) in input.lines.iter().enumerate() {
        let id = line.product_id.trim();
        let Some(product) = products.get(id).filter(|p| p.kind != 2) else {
            problems.push(Problem::rule(format!("lines.{index}.product_id"), CatalogRule::Unknown));
            continue;
        };
        let options = all_options.get(id).map_or(&[][..], Vec::as_slice);
        let Ok(chosen) = choose(options, &line.options) else {
            problems.push(Problem::key(
                format!("lines.{index}.options"),
                "cart.please_select_attribute",
            ));
            continue;
        };
        let name = line
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .or_else(|| product.name.clone())
            .unwrap_or_else(|| product.sku.clone());
        match OrderLine::new(
            id,
            &name,
            &product.sku,
            line.qty.clone(),
            line.price.clone(),
            line.tax_rate.clone(),
            encode(&chosen),
            decimals,
        ) {
            Ok(built) => lines.push(built),
            Err(problem) => problems.push(Problem::line(&format!("lines.{index}."), problem, decimals)),
        }
    }
    Ok(lines)
}

/// Active options of products `ids`, by product, as stored.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
pub async fn product_options(ids: &[String]) -> laravel::Result<BTreeMap<String, Vec<ProductOption>>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows: Vec<(String, String, String, Decimal, String)> = db::query!(
        "SELECT product_id, attribute_group_id::text, name, COALESCE(add_price, 0), COALESCE(slug, '')
         FROM gp247_shop_product_attribute
         WHERE product_id IN ({...ids}) AND COALESCE(status, 1) = 1 ORDER BY product_id, attribute_group_id, sort, id"
    )
    .select_as()
    .await?;
    let mut options: BTreeMap<String, Vec<ProductOption>> = BTreeMap::new();
    for (product, group_id, name, add_price, slug) in rows {
        options.entry(product).or_default().push(ProductOption {
            group_id,
            name,
            add_price,
            slug,
        });
    }
    Ok(options)
}

/// Writes the order in one transaction.
async fn write(
    context: &WriteContext,
    input: &NewOrder,
    address: &BTreeMap<String, Option<String>>,
    lines: &[OrderLine],
    sale: &SaleSettings,
    places: u32,
) -> laravel::Result<Result<Created, Vec<Problem>>> {
    let admin = admin_of(context);
    let draft = OrderDraft {
        origin: Origin::Admin(&admin),
        store: &context.store,
        customer: chosen_customer(input),
        header: address,
        comment: input.comment.as_deref(),
        status: input.status,
        currency: &input.currency,
        exchange_rate: &input.exchange_rate,
        payment_method: input.payment_method.as_deref(),
        shipping_method: input.shipping_method.as_deref(),
        shipping: &input.shipping,
        discount: &input.discount,
        lines,
        places,
        token: input.token.as_deref().map(str::trim).filter(|token| !token.is_empty()),
        sale,
    };
    let result = db::transaction(async |tx| {
        let order = match write_order(tx, &draft).await? {
            Written::New(order) => order,
            // The form was posted twice: the first post (it has committed) made the order.
            Written::Replayed(first) => return Ok((first, false)),
        };
        let mut skipped = false;
        if input.received > Decimal::from(0) {
            let entry = Entry {
                kind: EntryKind::Payment,
                amount: input.received.clone(),
                method: input.payment_method.clone(),
                reference: None,
                paid_at: None,
                note: Some("Recorded at order creation".into()),
                source: Source::Manual,
                history: None,
            };
            if let Err(error) = record(tx, &order, &entry, &admin).await {
                match error.downcast_ref::<OrderRule>() {
                    Some(OrderRule::PeriodClosed) => skipped = true,
                    _ => return Err(error),
                }
            }
        }
        Ok((order.id, skipped))
    })
    .await;
    match result {
        Ok((id, money_skipped)) => Ok(Ok(Created { id, money_skipped })),
        Err(error) => match (error.downcast_ref::<WriteRefusal>(), error.downcast_ref::<OrderRule>()) {
            (Some(WriteRefusal::OutOfStock(index)), _) => Ok(Err(vec![Problem::over_stock(
                format!("lines.{index}.qty"),
                &lines[*index].sku,
                &lines[*index].qty,
            )])),
            (Some(WriteRefusal::CustomerGone), _) => Ok(Err(vec![Problem::rule("customer_id", CatalogRule::Unknown)])),
            (None, Some(OrderRule::UnknownStatus)) => {
                Ok(Err(vec![Problem::key("status", OrderRule::UnknownStatus.key())]))
            }
            _ => Err(error),
        },
    }
}
