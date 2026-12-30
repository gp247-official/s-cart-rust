//! Create and edit screens of orders (ADR-shop-admin-order-screen-composition): the create page `order/create` with
//! its product picker `order/product_search` and customer lookup `order/user_info`, and the edit actions posted under
//! the detail — header `info`, fee row `total`, line `item` and `item/{detail}/delete`. Every lookup is limited to
//! the order's store (DO3).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-order-create-line-normalization
// @aidlc-story US-SADM-order-item-attribute-select
// @aidlc-story US-SADM-order-create-stock-feedback
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-story US-SADM-order-finalized-lock
// @aidlc-adr ADR-shop-admin-order-screen-composition

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::kernel::StoreId;
use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use super::common::{create_context, owner_context, rule_message, store_choices};
use crate::payment_request::application::service::PaymentContext;
use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::field_set;
use crate::shop_address::domain::field::Context;
use crate::shop_address::domain::resolution::AddressMeta;
use crate::shop_address::infrastructure::block::{BlockInput, build, endpoint_base};
use crate::shop_admin::application::order::create::{
    NewLine, NewOrder, Problem, Reason, create_order, product_options,
};
use crate::shop_admin::application::order::edit::{LineInput, LineTax, remove_line, save_line, set_fee, update_header};
use crate::shop_admin::application::order::queries::{StatusTable, statuses};
use crate::shop_admin::application::order::settings::OrderSettings;
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_shipping::application::shipments::bookable;
use crate::storefront::application::display_currency::active_currencies;

/// Problems as field errors, translated.
fn problems_of(problems: &[Problem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for problem in problems {
        let message = match &problem.reason {
            Reason::Rule(rule) => rule_message(rule, labels),
            Reason::Key(key) => labels.get(key, &[]),
            Reason::Text(text) => text.clone(),
            Reason::OverStock { sku, qty } => labels.get("cart.item_over_qty", &[("sku", sku), ("qty", qty)]),
        };
        errors.add(problem.field.as_str(), message);
    }
    errors
}

/// A business refusal shown on the page.
async fn refused(rule: &OrderRule) -> laravel::Result<Redirect> {
    let mut errors = InvalidInput::new();
    errors.add("order", translator().await?.get(rule.key(), &[]));
    Err(errors.into())
}

/// Address block of a form of `store` (B9 `AddressFields`): the fields of the country, the current values with their
/// stored codes, the countries of the shop and the endpoints the lists load from.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-address-city-district
pub async fn address_props(
    store: &StoreId,
    mut values: BTreeMap<String, String>,
    meta: Option<&str>,
) -> laravel::Result<serde_json::Value> {
    let address = AddressContext::load(store, current_locale()).await?;
    let set = field_set(&address, values.get("country").map(String::as_str), Context::AdminOrder).await?;
    // WHY only an empty form: on an order without a country, showing the shop's would save it with the next change.
    if values.is_empty()
        && let Some(country) = &set.country
    {
        values.insert("country".into(), country.clone());
    }
    let meta = meta.and_then(AddressMeta::from_json);
    let block = build(
        &address,
        &BlockInput {
            set: &set,
            values: &values,
            meta: meta.as_ref(),
            errors: &BTreeMap::new(),
            area: "shop-admin-order",
        },
    )
    .await?;
    for (field, code) in block["codes"].as_object().into_iter().flatten() {
        values.insert(format!("{field}_code"), code.as_str().unwrap_or_default().to_string());
    }
    Ok(serde_json::json!({
        "schema": set.public(), "values": values, "countries": block["countries"], "texts": block["texts"],
        "endpoint": endpoint_base(), "locale": address.locale().as_str(),
    }))
}

/// What both forms show of a store: contact fields on and required, and the methods running.
///
/// # Errors
///
/// Configuration or registry failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn form_props(store: &StoreId) -> laravel::Result<serde_json::Value> {
    let settings = OrderSettings::load(store).await?;
    let contact: Vec<serde_json::Value> = ["first_name", "last_name", "email", "phone", "company"]
        .into_iter()
        .filter(|field| settings.shows(field))
        .map(|field| serde_json::json!({ "name": field, "required": settings.requires(field) }))
        .collect();
    let payments = PaymentContext::load().await?;
    let payment: Vec<String> = payments
        .gateways
        .running(store, &payments.snapshot)
        .into_iter()
        .map(|gateway| gateway.key)
        .collect();
    let shipping: Vec<String> = bookable(store)
        .await?
        .into_iter()
        .map(|(carrier, _)| carrier.id)
        .collect();
    Ok(serde_json::json!({
        "contact": contact,
        "paymentMethods": payment, "paymentRequired": settings.needs_payment_method(),
        "shippingMethods": shipping, "shippingRequired": settings.needs_shipping_method(),
    }))
}

/// `GET order/create` — the create page; `?store_id=` shows the form of that store (root administrator).
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn create(Query(query): Query<PickerQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let store = picked_store(query.store_id, &scope);
    let currencies: Vec<serde_json::Value> = active_currencies()
        .await?
        .into_iter()
        .map(|c| serde_json::json!({ "code": c.code.as_str(), "rate": c.exchange_rate.value().to_string(), "base": c.is_base }))
        .collect();
    Ok(inertia::render(
        "shop::order/OrderCreate",
        props! {
            "statuses" => statuses(StatusTable::Order).await?,
            "currencies" => currencies,
            "stores" => store_choices(&scope).await?,
            "storeId" => store.as_str(),
            "token" => laravel::str::uuid7().to_string(),
            "form" => form_props(&store).await?,
            "address" => address_props(&store, BTreeMap::new(), None).await?,
        },
    ))
}

/// A posted line.
#[laravel::input]
pub struct LineForm {
    #[validate(required, max_length(36))]
    product_id: String,
    #[validate(required, min_value(0), max_value(1_000_000_000))]
    qty: Decimal,
    #[validate(required, min_value(0), max_value(500_000_000_000))]
    price: Decimal,
    #[serde(default)]
    #[validate(min_value(0), max_value(1000))]
    tax: Option<Decimal>,
    #[serde(default)]
    #[validate(max_length(255))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_items(30))]
    options: BTreeMap<String, String>,
}

/// The posted create form.
#[laravel::input]
#[validate(authenticated)]
pub struct CreateForm {
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    customer_id: Option<String>,
    #[serde(default)]
    #[validate(max_items(40), each(max_length(300)))]
    contact: BTreeMap<String, Option<String>>,
    #[serde(default)]
    #[validate(max_length(300))]
    comment: Option<String>,
    #[validate(required, min_value(1), max_value(100_000))]
    status: i32,
    #[validate(required, max_length(10))]
    currency: String,
    #[validate(required, min_value(0), max_value(1_000_000_000))]
    exchange_rate: Decimal,
    #[serde(default)]
    #[validate(max_length(100))]
    payment_method: Option<String>,
    #[serde(default)]
    #[validate(max_length(100))]
    shipping_method: Option<String>,
    #[serde(default)]
    shipping: Option<Decimal>,
    #[serde(default)]
    discount: Option<Decimal>,
    #[serde(default)]
    received: Option<Decimal>,
    #[serde(default)]
    #[validate(max_items(200))]
    lines: Vec<LineForm>,
    #[serde(default)]
    #[validate(max_length(50))]
    token: Option<String>,
}

/// `POST order/create` — creates the order and opens it.
///
/// # Errors
///
/// Field errors (lines, address, stock); database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-create-line-normalization
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CreateForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let context = create_context(&user, &scope, form.store_id.as_deref(), &labels).await?;
    let zero = Decimal::from(0);
    let input = NewOrder {
        customer_id: form.customer_id,
        contact: form
            .contact
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| (k, v)))
            .collect(),
        comment: form.comment,
        status: form.status,
        currency: form.currency.to_uppercase(),
        exchange_rate: form.exchange_rate,
        payment_method: form.payment_method,
        shipping_method: form.shipping_method,
        shipping: form.shipping.unwrap_or_else(|| zero.clone()),
        discount: form.discount.unwrap_or_else(|| zero.clone()),
        received: form.received.unwrap_or_else(|| zero.clone()),
        lines: form
            .lines
            .into_iter()
            .map(|l| NewLine {
                product_id: l.product_id,
                qty: l.qty,
                price: l.price,
                tax_rate: l.tax.unwrap_or_else(|| zero.clone()),
                name: l.name,
                options: l.options,
            })
            .collect(),
        token: form.token,
    };
    let created = match create_order(&context, &input).await? {
        Ok(created) => created,
        Err(problems) => return Err(problems_of(&problems, &labels).into()),
    };
    let message = if created.money_skipped {
        "admin.order.created_money_skipped"
    } else {
        "action.create_success"
    };
    inertia::flash(STATUS_FLASH, labels.get(message, &[]))?;
    Ok(Redirect::to(route!(super::order::show, &created.id)?))
}

/// The store asked for when the administrator may work on it, else their own.
fn picked_store(asked: Option<String>, scope: &AdminStore) -> StoreId {
    asked
        .filter(|store| scope.may_touch(store))
        .and_then(|store| StoreId::parse(&store).ok())
        .unwrap_or_else(|| scope.store().clone())
}

/// Picker query.
#[laravel::query]
pub struct PickerQuery {
    #[validate(max_length(100))]
    term: Option<String>,
    #[validate(max_length(36))]
    store_id: Option<String>,
}

/// A product the picker offers.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedProduct {
    id: String,
    sku: String,
    name: String,
    price: String,
    stock: String,
    buy_out_of_stock: bool,
    tax_rate: String,
    attributes: Vec<PickedGroup>,
}

/// An attribute group of a picked product.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedGroup {
    group_id: String,
    group_name: String,
    options: Vec<serde_json::Value>,
}

/// The attribute groups of products `ids` with their options, by product (picker and lines of the detail).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
pub async fn option_groups(ids: &[String]) -> laravel::Result<BTreeMap<String, Vec<PickedGroup>>> {
    let names: BTreeMap<String, String> = db::query!("SELECT id::text, name FROM gp247_shop_attribute_group")
        .select_as::<(String, String)>()
        .await?
        .into_iter()
        .collect();
    let mut all = BTreeMap::new();
    for (product, options) in product_options(ids).await? {
        let mut by_group: BTreeMap<String, Vec<serde_json::Value>> = BTreeMap::new();
        for option in options {
            by_group
                .entry(option.group_id)
                .or_default()
                .push(serde_json::json!({ "name": option.name, "addPrice": option.add_price.to_string() }));
        }
        let groups = by_group
            .into_iter()
            .map(|(group_id, options)| PickedGroup {
                group_name: names.get(&group_id).cloned().unwrap_or_else(|| format!("#{group_id}")),
                group_id,
                options,
            })
            .collect();
        all.insert(product, groups);
    }
    Ok(all)
}

/// `GET order/product_search` — at most 15 products of the store (no group products) with their options, stock and tax.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
pub async fn product_search(
    Query(query): Query<PickerQuery>,
    scope: AdminStore,
) -> laravel::Result<Json<Vec<PickedProduct>>> {
    let store_id = picked_store(query.store_id, &scope);
    let store = store_id.as_str();
    let term = query.term.unwrap_or_default().trim().to_string();
    let locale = current_locale();
    let lang = locale.as_str();
    let settings = OrderSettings::load(&store_id).await?;
    let (sale, rates) = (settings.sale(), settings.tax_rates().await?);
    let rows: Vec<(String, String, Option<String>, Decimal, Decimal, String)> = db::query!(
        "SELECT p.id, p.sku, d.name, COALESCE(p.price, 0), COALESCE(p.stock, 0),
                COALESCE(p.tax_id, '0')
         FROM gp247_shop_product p LEFT JOIN gp247_shop_product_description d ON d.product_id = p.id AND d.lang = {lang}
         WHERE p.store_id = {store} AND COALESCE(p.kind, 0) <> 2
           AND (strpos(lower(p.sku), lower({term}::text)) > 0 OR strpos(lower(COALESCE(d.name, '')), lower({term}::text)) > 0)
         ORDER BY p.sku LIMIT 15"
    )
    .select_as()
    .await?;
    let ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let mut groups = option_groups(&ids).await?;
    let mut picked = Vec::with_capacity(rows.len());
    for (id, sku, name, price, stock, tax) in rows {
        picked.push(PickedProduct {
            name: name.unwrap_or_else(|| sku.clone()),
            sku,
            price: price.normalized().to_string(),
            stock: stock.normalized().to_string(),
            buy_out_of_stock: !(sale.manage_stock && !sale.sell_out_of_stock),
            tax_rate: rates
                .get(tax.trim())
                .map_or_else(|| "0".to_string(), |rate| rate.normalized().to_string()),
            attributes: groups.remove(&id).unwrap_or_default(),
            id,
        });
    }
    Ok(Json(picked))
}

/// A customer the create form offers.
#[derive(Debug, Serialize, db::FromRow)]
pub struct PickedCustomer {
    id: String,
    name: String,
    email: Option<String>,
}

/// `GET order/customer_search` — at most 15 customers of the store by name, email or phone (S-Cart PHP prints every
/// customer into the page; a search keeps the page small on a large shop).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn customer_search(
    Query(query): Query<PickerQuery>,
    scope: AdminStore,
) -> laravel::Result<Json<Vec<PickedCustomer>>> {
    let store = picked_store(query.store_id, &scope);
    let store = store.as_str();
    let term = query.term.unwrap_or_default().trim().to_string();
    let found = db::query!(
        "SELECT id, trim(concat_ws(' ', first_name, last_name)) AS name, email FROM gp247_shop_customer
         WHERE COALESCE(store_id, '1') = {store}
           AND strpos(lower(concat_ws(' ', first_name, last_name, email, phone)), lower({term}::text)) > 0
         ORDER BY first_name, id LIMIT 15"
    )
    .select_as()
    .await?;
    Ok(Json(found))
}

/// Customer query.
#[laravel::query]
pub struct CustomerQuery {
    #[validate(required, max_length(36))]
    id: String,
}

/// `GET order/user_info` — a customer of the administrator's stores with the address of their default book entry.
///
/// # Errors
///
/// `404` for a customer outside the stores; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn user_info(
    Query(query): Query<CustomerQuery>,
    scope: AdminStore,
) -> laravel::Result<Json<serde_json::Value>> {
    #[derive(Debug, Serialize, db::FromRow)]
    struct Customer {
        first_name: String,
        last_name: Option<String>,
        email: Option<String>,
        phone: Option<String>,
        company: Option<String>,
        country: Option<String>,
        postcode: Option<String>,
        city: Option<String>,
        district: Option<String>,
        ward: Option<String>,
        address1: Option<String>,
        address2: Option<String>,
        #[serde(skip)]
        store_id: String,
    }
    let id = query.id;
    let customer = db::query!(
        "SELECT c.first_name, c.last_name, c.email, COALESCE(a.phone, c.phone) AS phone, c.company,
                COALESCE(a.country, c.country) AS country, COALESCE(a.postcode, c.postcode) AS postcode,
                COALESCE(a.city, c.city) AS city, COALESCE(a.district, c.district) AS district,
                COALESCE(a.ward, c.ward) AS ward, a.address1, a.address2, COALESCE(c.store_id, '1') AS store_id
         FROM gp247_shop_customer c LEFT JOIN gp247_shop_customer_address a ON a.id = c.address_id
         WHERE c.id = {id}"
    )
    .select_as::<Customer>()
    .await?
    .into_iter()
    .next()
    .filter(|c| scope.may_touch(&c.store_id))
    .ok_or_else(|| laravel::abort(404))?;
    Ok(Json(serde_json::to_value(customer)?))
}

/// The store of order `id` when the administrator may touch it.
async fn order_store(id: &str, scope: &AdminStore) -> laravel::Result<String> {
    db::query!("SELECT COALESCE(store_id, '1') FROM gp247_shop_order WHERE id = {id}")
        .scalar::<String>()
        .await?
        .filter(|s| scope.may_touch(s))
        .ok_or_else(|| laravel::abort(404))
}

/// Posted header.
#[laravel::input]
#[validate(authenticated)]
pub struct HeaderForm {
    #[serde(default)]
    #[validate(max_items(40), each(max_length(300)))]
    values: BTreeMap<String, Option<String>>,
}

/// `POST order/detail/{id}/info` — changes header fields.
///
/// # Errors
///
/// `404`; field errors; `order` error when finalized.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
pub async fn info(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<HeaderForm>,
) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let context = owner_context(&user, &scope, &store);
    let values = form
        .values
        .into_iter()
        .map(|(k, v)| (k, v.unwrap_or_default()))
        .collect();
    finish(update_header(&context, &id, &values).await?).await
}

/// Posted fee row.
#[laravel::input]
#[validate(authenticated)]
pub struct FeeForm {
    #[validate(required, one_of(["shipping", "discount", "other_fee"]))]
    code: String,
    #[validate(required, min_value(0), max_value(500_000_000_000))]
    value: Decimal,
}

/// `POST order/detail/{id}/total` — sets a fee row.
///
/// # Errors
///
/// As [`info`].
///
/// AI-DLC: unit shop-admin · story US-SADM-order-discount-pre-tax
pub async fn total(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<FeeForm>,
) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let context = owner_context(&user, &scope, &store);
    finish(set_fee(&context, &id, &form.code, &form.value).await?).await
}

/// Posted line of the detail.
#[laravel::input]
#[validate(authenticated)]
pub struct ItemForm {
    #[serde(default)]
    #[validate(max_length(36))]
    detail_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    product_id: Option<String>,
    #[validate(required, min_value(0), max_value(1_000_000_000))]
    qty: Decimal,
    #[validate(required, min_value(0), max_value(500_000_000_000))]
    price: Decimal,
    #[serde(default)]
    #[validate(min_value(0), max_value(500_000_000_000))]
    tax: Option<Decimal>,
    #[serde(default)]
    #[validate(min_value(0), max_value(1000))]
    tax_rate: Option<Decimal>,
    #[serde(default)]
    #[validate(max_length(255))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_items(30))]
    options: BTreeMap<String, String>,
}

/// `POST order/detail/{id}/item` — adds or changes a line.
///
/// # Errors
///
/// As [`info`]; a `qty` error when the stock is short.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-stock-parity
pub async fn item(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<ItemForm>,
) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let context = owner_context(&user, &scope, &store);
    let input = LineInput {
        product_id: form.product_id.unwrap_or_default(),
        qty: form.qty,
        price: form.price,
        tax: match (form.tax, form.tax_rate) {
            (Some(amount), _) => LineTax::Amount(amount),
            (None, Some(rate)) => LineTax::Rate(rate),
            (None, None) => LineTax::Keep,
        },
        name: form.name,
        options: form.options,
    };
    let detail = form.detail_id.filter(|d| !d.is_empty());
    finish(
        save_line(&context, &id, detail.as_deref(), &input)
            .await?
            .map(|r| r.map(|_| ())),
    )
    .await
}

/// `POST order/detail/{id}/item/{detail}/delete` — removes a line.
///
/// # Errors
///
/// As [`info`].
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
pub async fn remove_item(
    Params((id, detail)): Params<(String, String)>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
) -> laravel::Result<Redirect> {
    let store = order_store(&id, &scope).await?;
    let context = owner_context(&user, &scope, &store);
    finish(remove_line(&context, &id, &detail).await?).await
}

/// The answer of an edit: back with a toast, field errors, or the lock refusal.
async fn finish<T>(outcome: Result<Result<T, Vec<Problem>>, OrderRule>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    match outcome {
        Err(rule) => refused(&rule).await,
        Ok(Err(problems)) => Err(problems_of(&problems, &labels).into()),
        Ok(Ok(_)) => {
            inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
            Ok(Redirect::back())
        }
    }
}
