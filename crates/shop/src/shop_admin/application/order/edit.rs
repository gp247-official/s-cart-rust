//! Changing an order that is not finalized (S-Cart PHP `saveOrderInfo`, `updateTotalRow`, `HasOrderItems`;
//! ADR-shop-admin-order-service-layer decision 4): the header fields of the whitelist, the shipping / discount / other
//! fee rows, and the lines — each change one transaction with the order locked, the stock moved by the difference, the
//! money computed again and one history line per change. A finalized order refuses all of them in the service (DO2).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-finalized-lock
// @aidlc-story US-SADM-order-audit-trail
// @aidlc-story US-SADM-order-stock-parity
// @aidlc-story US-SADM-order-item-attribute-select
// @aidlc-story US-SADM-order-discount-pre-tax
// @aidlc-adr ADR-shop-admin-order-service-layer
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

use std::collections::{BTreeMap, BTreeSet};

use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::kernel::StoreId;
use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;

use super::create::{ADDRESS, ADDRESS_META, Problem, address_of, product_options};
use super::placed;
use super::purposes::close_all_checkouts;
use super::queries::OrderMoney;
use super::recompute::{money_places, recompute};
use super::record::{LockedOrder, admin_of, append_history, lock_order};
use super::settings::OrderSettings;
use super::{OrderOutcome, refusal};
use crate::compat_foundation::application::stock::{return_stock, take_stock};
use crate::payment_request::application::service::PaymentContext;
use crate::shop_address::domain::resolution::AddressMeta;
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::domain::order::attributes::{choose, decode, encode};
use crate::shop_admin::domain::order::guards::ensure_editable;
use crate::shop_admin::domain::order::history::{field_change, line_added, line_edited, line_removed};
use crate::shop_admin::domain::order::lines::{
    LineProblem, OrderLine, check_amount, check_price, check_quantity, check_tax_rate, line_amount, rate_from_tax,
};
use crate::shop_admin::domain::order::money::{FeeProblem, check_fee};
use crate::shop_admin::domain::problems::CatalogRule;

/// Header fields an administrator changes on the detail (email stays read-only), with their longest length.
pub const HEADER_FIELDS: [(&str, usize); 15] = [
    ("first_name", 100),
    ("last_name", 100),
    ("phone", 20),
    ("company", 100),
    ("city", 100),
    ("district", 100),
    ("ward", 100),
    ("address1", 100),
    ("address2", 100),
    ("address3", 100),
    ("country", 10),
    ("postcode", 10),
    ("comment", 300),
    ("payment_method", 100),
    ("shipping_method", 100),
];

/// What an edit came to: written, or refused field by field (nothing written).
pub type EditOutcome<T> = Result<T, Vec<Problem>>;

/// A field error as the business error of the transaction.
#[derive(Debug, thiserror::Error)]
#[error("refused: {0:?}")]
struct Refused(Vec<Problem>);

/// Runs `work` on order `order_id` of `context.store`, locked and editable.
async fn editing<T, F>(context: &WriteContext, order_id: &str, work: F) -> laravel::Result<OrderOutcome<EditOutcome<T>>>
where
    F: AsyncFnOnce(&mut Transaction<'_>, LockedOrder, String) -> laravel::Result<T>,
{
    let admin = admin_of(context);
    let store = context.store.clone();
    let result = db::transaction(async |tx| {
        let order = lock_order(tx, &store, order_id)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        ensure_editable(order.status).map_err(laravel::Error::from)?;
        work(tx, order, admin.clone()).await
    })
    .await;
    match result {
        Ok(value) => Ok(Ok(Ok(value))),
        Err(error) => {
            if let Some(Refused(problems)) = error.downcast_ref::<Refused>() {
                return Ok(Ok(Err(problems.clone())));
            }
            refusal(error).map(|outcome| outcome.map(Ok))
        }
    }
}

/// Changes header fields of the whitelist; one history line per changed field. Returns how many changed.
///
/// # Errors
///
/// Outer: database failures, `404`. Inner: [`OrderRule::Locked`]; refused fields (first name required, lengths).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
pub async fn update_header(
    context: &WriteContext,
    order_id: &str,
    values: &BTreeMap<String, String>,
) -> laravel::Result<OrderOutcome<EditOutcome<usize>>> {
    let settings = OrderSettings::load(&context.store).await?;
    let mut problems = Vec::new();
    for (field, max) in HEADER_FIELDS {
        match values.get(field).map(|v| v.trim()) {
            // WHY these only: a field the shop hides or added later must not block saving an older order (S-Cart PHP
            // `saveOrderInfo`).
            Some("")
                if field == "first_name"
                    || (matches!(field, "phone" | "address1" | "country") && settings.shows(field)) =>
            {
                problems.push(Problem::rule(field, CatalogRule::Required));
            }
            Some(v) if v.chars().count() > max => problems.push(Problem::rule(field, CatalogRule::TooLong { max })),
            _ => {}
        }
    }
    if !problems.is_empty() {
        return Ok(Ok(Err(problems)));
    }
    let outcome = editing(context, order_id, async |tx, order, admin| {
        let id = order.id.as_str();
        let stored = read_header(tx, id).await?;
        let mut header = stored.clone();
        for (field, _) in HEADER_FIELDS {
            if let Some(new) = values.get(field).map(|v| v.trim()) {
                header.insert(field.to_string(), (!new.is_empty()).then(|| new.to_string()));
            }
        }
        let known: BTreeSet<String> = stored
            .get(ADDRESS_META)
            .and_then(|meta| meta.as_deref())
            .and_then(AddressMeta::from_json)
            .map(|meta| meta.components.into_values().map(|c| c.code).collect())
            .unwrap_or_default();
        let sent_codes = || values.iter().filter(|(field, _)| field.ends_with("_code"));
        // WHY: the form always posts the codes it was given; naming an address nobody touched again could refuse it (a
        // ward its list no longer has) or lose its codes (a provider that is down).
        let touched = ADDRESS.iter().any(|field| header.get(*field) != stored.get(*field))
            || sent_codes().any(|(_, code)| !code.trim().is_empty() && !known.contains(code.trim()));
        if touched {
            let before: BTreeMap<String, String> = stored
                .iter()
                .filter_map(|(field, value)| value.clone().map(|v| (field.clone(), v)))
                .collect();
            let mut sent: BTreeMap<String, String> = header
                .iter()
                .filter(|(field, _)| ADDRESS.contains(&field.as_str()))
                .map(|(field, value)| (field.clone(), value.clone().unwrap_or_default()))
                .collect();
            sent.extend(sent_codes().map(|(k, v)| (k.clone(), v.clone())));
            let mut refused = Vec::new();
            let named = address_of(context, &sent, Some(&before), &mut refused).await?;
            if !refused.is_empty() {
                return Err(laravel::Error::from(Refused(refused)));
            }
            for (field, value) in named {
                // WHY `address_meta` too: the codes follow the address they name (written, not listed in the history).
                if ADDRESS.contains(&field.as_str()) || field == ADDRESS_META {
                    header.insert(field, value);
                }
            }
        }
        let mut changed = 0;
        for (field, _) in HEADER_FIELDS {
            let text = |of: &BTreeMap<String, Option<String>>| of.get(field).cloned().flatten().unwrap_or_default();
            let (old, new) = (text(&stored), text(&header));
            if old != new {
                append_history(tx, id, &field_change(field, &old, &new), &admin, order.status).await?;
                changed += 1;
            }
        }
        if header != stored {
            write_header(tx, id, &header).await?;
        }
        let way = header.get("payment_method").cloned().flatten().unwrap_or_default();
        let outside = stored.get("payment_method") != header.get("payment_method")
            && !collects_online(&context.store, &way).await?;
        if outside {
            // WHY: the order no longer waits for a gateway, so its messages leave now and nothing cancels it for being unpaid.
            placed::release(tx, id).await?;
        }
        Ok((changed, outside))
    })
    .await?;
    if let Ok(Ok((_, true))) = &outcome
        && let Err(error) = close_all_checkouts(order_id).await
    {
        // WHY reported: the order is saved, and its page no longer offers the gateway anyway.
        laravel::report(error);
    }
    Ok(outcome.map(|edited| edited.map(|(changed, _)| changed)))
}

/// Whether way to pay `key` collects money online for `store`.
async fn collects_online(store: &StoreId, key: &str) -> laravel::Result<bool> {
    let context = PaymentContext::load().await?;
    Ok(context.gateways.collects(key, store, &context.snapshot))
}

/// The header fields of order `id`, with the stored address codes.
async fn read_header(tx: &mut Transaction<'_>, id: &str) -> laravel::Result<BTreeMap<String, Option<String>>> {
    let text = db::query!(
        tx,
        "SELECT json_build_object('first_name', first_name, 'last_name', last_name, 'phone', phone, 'company', company,
                'city', city, 'district', district, 'ward', ward, 'address1', address1, 'address2', address2,
                'address3', address3, 'country', country, 'postcode', postcode, 'comment', comment,
                'payment_method', payment_method, 'shipping_method', shipping_method, 'address_meta', address_meta)::text
         FROM gp247_shop_order WHERE id = {id}"
    )
    .scalar::<String>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    // WHY `?` and no default: the whole header is written back, so an unreadable row must stop the edit, not blank it.
    Ok(serde_json::from_str(&text)?)
}

/// Writes every header field of order `id` (one statement; column names are fixed, values bound).
async fn write_header(
    tx: &mut Transaction<'_>,
    id: &str,
    header: &BTreeMap<String, Option<String>>,
) -> laravel::Result<()> {
    let get = |field: &str| header.get(field).cloned().flatten();
    let (first, last, phone, company, city) = (
        get("first_name").unwrap_or_default(),
        get("last_name"),
        get("phone"),
        get("company"),
        get("city"),
    );
    let (district, ward, a1, a2, a3) = (
        get("district"),
        get("ward"),
        get("address1"),
        get("address2"),
        get("address3"),
    );
    let (country, postcode, comment, payment, shipping) = (
        get("country"),
        get("postcode"),
        get("comment"),
        get("payment_method"),
        get("shipping_method"),
    );
    let meta = get(ADDRESS_META);
    db::query!(
        tx,
        "UPDATE gp247_shop_order SET first_name = {first}, last_name = {last}, phone = {phone}, company = {company},
                city = {city}, district = {district}, ward = {ward}, address1 = {a1}, address2 = {a2}, address3 = {a3},
                country = {country}, postcode = {postcode}, comment = {comment}, payment_method = {payment},
                shipping_method = {shipping}, address_meta = {meta}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Sets fee row `code` (`shipping`, `discount`, `other_fee`) and computes the order again.
///
/// # Errors
///
/// Outer: database failures, `404`. Inner: [`OrderRule::Locked`]; a refused value (unknown row, negative, a discount
/// above the goods — DO9).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-discount-pre-tax
pub async fn set_fee(
    context: &WriteContext,
    order_id: &str,
    code: &str,
    value: &Decimal,
) -> laravel::Result<OrderOutcome<EditOutcome<bool>>> {
    let money = OrderMoney::load().await?;
    editing(context, order_id, async |tx, order, admin| {
        let id = order.id.as_str();
        let (subtotal, old) = db::query!(
            tx,
            "SELECT COALESCE(subtotal, 0),
                    CASE {code}::text WHEN 'shipping' THEN COALESCE(shipping, 0) WHEN 'discount' THEN COALESCE(discount, 0)
                                      ELSE COALESCE(other_fee, 0) END
             FROM gp247_shop_order WHERE id = {id}"
        )
        .select_as::<(Decimal, Decimal)>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
        match check_fee(code, value, &subtotal, money.precision(&order.currency)) {
            Ok(()) => {}
            Err(problem) => {
                return Err(laravel::Error::from(Refused(vec![match problem {
                    FeeProblem::DiscountOverSubtotal => Problem::key("value", "admin.order.discount_over_subtotal"),
                    FeeProblem::UnknownRow => Problem::rule("value", CatalogRule::NotAllowed),
                    FeeProblem::Invalid => Problem::rule("value", CatalogRule::NotNumber),
                }])));
            }
        }
        if old == *value {
            return Ok(false);
        }
        match code {
            "shipping" => db::query!(tx, "UPDATE gp247_shop_order SET shipping = {value} WHERE id = {id}").update().await?,
            "discount" => db::query!(tx, "UPDATE gp247_shop_order SET discount = {value} WHERE id = {id}").update().await?,
            _ => db::query!(tx, "UPDATE gp247_shop_order SET other_fee = {value} WHERE id = {id}").update().await?,
        };
        recompute(tx, &order).await?;
        append_history(tx, id, &field_change(code, &old.normalized().to_string(), &value.normalized().to_string()), &admin, order.status).await?;
        Ok(true)
    })
    .await
}

/// How the tax of a line is given.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-create-line-normalization
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineTax {
    /// The rate stays (no tax on a new line): the amount follows the quantity and price.
    Keep,
    /// An amount was typed; its rate is derived, as in S-Cart PHP.
    Amount(Decimal),
    /// A rate in percent (a product just picked).
    Rate(Decimal),
}

/// A stored line as an edit reads it.
#[derive(Debug, Clone, db::FromRow)]
struct StoredLine {
    product_id: String,
    qty: Decimal,
    price: Decimal,
    tax: Decimal,
    tax_rate: Decimal,
    discount: Decimal,
    attribute: Option<String>,
}

/// A line added or changed on the detail.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineInput {
    /// Product (only for a new line; a line never changes product).
    pub product_id: String,
    /// Quantity.
    pub qty: Decimal,
    /// Unit price, options included.
    pub price: Decimal,
    /// Tax of the line.
    pub tax: LineTax,
    /// Name (new line; product name when empty).
    pub name: Option<String>,
    /// Chosen option of each group.
    pub options: BTreeMap<String, String>,
}

/// Adds a line (`detail_id` `None`) or changes one; the stock moves by the difference of quantity.
///
/// # Errors
///
/// Outer: database failures, `404`. Inner: [`OrderRule::Locked`]; refused fields (product, options, quantity, price,
/// stock — `cart.item_over_qty`).
///
/// AI-DLC: unit shop-admin · story US-SADM-order-stock-parity
pub async fn save_line(
    context: &WriteContext,
    order_id: &str,
    detail_id: Option<&str>,
    input: &LineInput,
) -> laravel::Result<OrderOutcome<EditOutcome<String>>> {
    let settings = OrderSettings::load(&context.store).await?;
    let (decimals, sale) = (settings.decimal_quantities(), settings.sale());
    editing(context, order_id, async |tx, order, admin| {
        let refuse = |problem: Problem| laravel::Error::from(Refused(vec![problem]));
        let line_error = |problem| refuse(Problem::line("", problem, decimals));
        check_quantity(&input.qty, decimals).map_err(line_error)?;
        check_price(&input.price).map_err(line_error)?;
        match &input.tax {
            LineTax::Amount(tax) if *tax < Decimal::from(0) => return Err(line_error(LineProblem::TaxInvalid)),
            LineTax::Rate(rate) => check_tax_rate(rate).map_err(line_error)?,
            _ => {}
        }
        let id = order.id.as_str();
        let existing: Option<StoredLine> = match detail_id {
            Some(detail) => Some(
                db::query!(
                    tx,
                    "SELECT product_id, qty, price, tax, tax_rate, discount, attribute FROM gp247_shop_order_detail WHERE id = {detail} AND order_id = {id}"
                )
                .select_as::<StoredLine>()
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| laravel::abort(404))?,
            ),
            None => None,
        };
        let product = existing.as_ref().map_or_else(|| input.product_id.trim().to_string(), |e| e.product_id.clone());
        let store_id = order.store_id.as_str();
        // WHY only a new line: a stored line's stock moves with its product wherever that product is now.
        let (is_new, locale) = (existing.is_none(), current_locale());
        let lang = locale.as_str();
        let row: Option<(String, Option<String>, i16)> = db::query!(
            tx,
            "SELECT p.sku, (SELECT d.name FROM gp247_shop_product_description d WHERE d.product_id = p.id AND d.lang = {lang}),
                    COALESCE(p.kind, 0)
             FROM gp247_shop_product p WHERE p.id = {product} AND ({is_new} = false OR p.store_id = {store_id})"
        )
        .select_as()
        .await?
        .into_iter()
        .next();
        let options = product_options(std::slice::from_ref(&product)).await?.remove(&product).unwrap_or_default();
        let old_options = existing.as_ref().map(|e| decode(e.attribute.as_deref())).unwrap_or_default();
        // WHY: a changed line keeps its stored options unless new ones are sent; one stored without any while its product
        // has options must be completed first.
        if row.is_some() && existing.is_some() && input.options.is_empty() && old_options.is_empty() && !options.is_empty() {
            return Err(refuse(Problem::key("options", "cart.please_select_attribute")));
        }
        let kept = existing.as_ref().filter(|_| input.options.is_empty()).map(|e| e.attribute.clone().unwrap_or_else(|| "[]".into()));
        let chosen = match (&row, &kept) {
            (_, Some(_)) => Vec::new(),
            (Some(_), None) => choose(&options, &input.options)
                .map_err(|_| refuse(Problem::key("options", "cart.please_select_attribute")))?,
            (None, None) if existing.is_some() => Vec::new(),
            (None, None) => return Err(refuse(Problem::rule("product_id", CatalogRule::Unknown))),
        };
        if row.as_ref().is_some_and(|r| r.2 == 2) {
            return Err(refuse(Problem::rule("product_id", CatalogRule::Unknown)));
        }
        let amount = input.qty.clone() * &input.price;
        // WHY before anything is written: the decimals follow what the order holds now.
        let places = money_places(tx, &order).await?;
        let zero = Decimal::from(0);
        let rate = match &input.tax {
            LineTax::Keep => existing.as_ref().map_or(zero, |e| e.tax_rate.clone()),
            LineTax::Rate(rate) => rate.clone(),
            LineTax::Amount(tax) => {
                let share = existing.as_ref().map_or(zero, |e| e.discount.clone());
                rate_from_tax(tax, &(amount.clone() - share))
            }
        };
        check_tax_rate(&rate).map_err(line_error)?;
        check_amount(&input.qty, &input.price).map_err(line_error)?;
        let before = old_options.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ");
        let after = if kept.is_some() || row.is_none() {
            before.clone()
        } else {
            chosen.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ")
        };
        let attribute = kept.unwrap_or_else(|| encode(&chosen));
        let product_exists = row.is_some();
        match existing {
            None => {
                let (sku, product_name, _) = row.clone().unwrap_or_default();
                let name = input.name.clone().filter(|n| !n.trim().is_empty()).or(product_name).unwrap_or_else(|| sku.clone());
                let line = OrderLine::new(&product, &name, &sku, input.qty.clone(), input.price.clone(), rate.clone(), attribute, decimals)
                    .map_err(line_error)?;
                if !take_stock(&product, &line.qty, &sale).await? {
                    return Err(refuse(Problem::over_stock("qty", &sku, &line.qty)));
                }
                let line_id = laravel::str::uuid7().to_string();
                let (currency, exchange, total) = (&order.currency, &order.exchange_rate, line.subtotal(places));
                let (qty, price, tax_rate, attr) = (&line.qty, &line.price, &line.tax_rate, &line.attribute);
                db::query!(
                    tx,
                    "INSERT INTO gp247_shop_order_detail (id, order_id, product_id, name, price, qty, store_id, total_price, discount,
                         tax, tax_rate, sku, currency, exchange_rate, attribute, created_at, updated_at)
                     VALUES ({line_id}, {id}, {product}, {name}, {price}, {qty}, {store_id}, {total}, 0, 0, {tax_rate}, {sku},
                         {currency}, {exchange}, {attr}, (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0))"
                )
                .insert()
                .await?;
                recompute(tx, &order).await?;
                append_history(tx, id, &line_added("Add product", &name), &admin, order.status).await?;
                Ok(line_id)
            }
            Some(old) => {
                let detail = detail_id.unwrap_or_default();
                let delta = input.qty.clone() - &old.qty;
                if product_exists && delta > Decimal::from(0) && !take_stock(&product, &delta, &sale).await? {
                    return Err(refuse(Problem::over_stock("qty", row.as_ref().map_or("", |r| r.0.as_str()), &input.qty)));
                }
                if product_exists && delta < Decimal::from(0) {
                    return_stock(&product, &(-delta.clone())).await?;
                }
                let (qty, price, total) = (&input.qty, &input.price, line_amount(&input.qty, &input.price, places));
                if product_exists {
                    db::query!(
                        tx,
                        "UPDATE gp247_shop_order_detail SET qty = {qty}, price = {price}, total_price = {total}, tax_rate = {rate},
                                attribute = {attribute}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
                         WHERE id = {detail}"
                    )
                    .update()
                    .await?;
                } else {
                    db::query!(
                        tx,
                        "UPDATE gp247_shop_order_detail SET qty = {qty}, price = {price}, total_price = {total}, tax_rate = {rate},
                                updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
                         WHERE id = {detail}"
                    )
                    .update()
                    .await?;
                }
                recompute(tx, &order).await?;
                let tax = db::query!(tx, "SELECT tax FROM gp247_shop_order_detail WHERE id = {detail}")
                    .scalar::<Decimal>()
                    .await?
                    .unwrap_or_else(|| old.tax.clone());
                let changes = [
                    ("qty", old.qty.normalized().to_string(), input.qty.normalized().to_string()),
                    ("price", old.price.normalized().to_string(), input.price.normalized().to_string()),
                    ("tax", old.tax.normalized().to_string(), tax.normalized().to_string()),
                    ("options", before, after),
                ];
                if let Some(content) = line_edited("Edit product", detail, &changes) {
                    append_history(tx, id, &content, &admin, order.status).await?;
                }
                Ok(detail.to_string())
            }
        }
    })
    .await
}

/// Removes a line; its goods go back to stock.
///
/// # Errors
///
/// Outer: database failures, `404`. Inner: [`OrderRule::Locked`].
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
pub async fn remove_line(
    context: &WriteContext,
    order_id: &str,
    detail_id: &str,
) -> laravel::Result<OrderOutcome<EditOutcome<()>>> {
    editing(context, order_id, async |tx, order, admin| {
        let id = order.id.as_str();
        let (product, qty, price): (String, Decimal, Decimal) = db::query!(
            tx,
            "SELECT product_id, qty, price FROM gp247_shop_order_detail WHERE id = {detail_id} AND order_id = {id}"
        )
        .select_as()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
        if !order.stock_returned && qty > Decimal::from(0) {
            return_stock(&product, &qty).await?;
        }
        db::query!(tx, "DELETE FROM gp247_shop_order_detail WHERE id = {detail_id}")
            .delete()
            .await?;
        recompute(tx, &order).await?;
        let content = line_removed(&product, &qty.normalized().to_string(), &price.normalized().to_string());
        append_history(tx, id, &content, &admin, order.status).await?;
        Ok(())
    })
    .await
}
