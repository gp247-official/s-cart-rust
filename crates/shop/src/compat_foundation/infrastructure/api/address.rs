//! `/api/v2/front/member/address`: the address book of a customer, with the rules of the site's own page.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-customer-address
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use std::collections::BTreeMap;

use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::infrastructure::api::handlers::account::data;
use gp247_core::kernel::{Locale, StoreId};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::member::{record_of, store_of};
use super::told::{addresses, default_address, refused, refused_field, sent, speak};
use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::field_set;
use crate::shop_address::domain::field::Context;
use crate::shop_address::domain::resolution::{AddressInput, AddressMeta, sent_mapped_field};
use crate::shop_address::infrastructure::block::codes;
use crate::shop_admin::application::customer::{CustomerRecord, field_set_for};
use crate::shop_admin::application::customer_address::{self, AddressRow, AddressSave};
use crate::storefront::infrastructure::forms::Posted;
use crate::storefront::infrastructure::middleware::CurrentCustomer;

/// The address block `posted` over the one stored. What was not sent stays as it is; but when some part of the place is
/// sent, the parts that were not go along with their codes, so that the whole of it is checked as on the form.
///
/// # Errors
///
/// Database or settings failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-address
pub(super) async fn address_over(
    posted: &Posted,
    store: &StoreId,
    locale: &Locale,
    form: Context,
    stored: &BTreeMap<String, String>,
    meta: Option<&str>,
) -> laravel::Result<AddressInput> {
    let mut address = posted.address();
    let old_country = stored.get("country").map(|country| country.trim()).unwrap_or_default();
    let moved = address
        .get("country")
        .is_some_and(|country| country.trim() != old_country);
    let context = AddressContext::load(store, locale.clone()).await?;
    let country = address
        .get("country")
        .map_or(old_country, |country| country.trim())
        .to_owned();
    let set = field_set(
        &context,
        Some(country.as_str()).filter(|country| !country.is_empty()),
        form,
    )
    .await?;
    if !moved && !sent_mapped_field(&set, &address) {
        return Ok(address);
    }
    let meta = meta.filter(|_| !moved).and_then(AddressMeta::from_json);
    let codes = codes(&set, meta.as_ref());
    for field in set.mapped().filter(|field| !field.required) {
        let code = format!("{}_code", field.name);
        if address.contains_key(&field.name) || address.contains_key(&code) {
            continue;
        }
        if let Some(value) = stored.get(&field.name) {
            address.insert(field.name.clone(), value.clone());
        }
        if let Some(known) = codes.get(&field.name) {
            address.insert(code, known.clone());
        }
    }
    Ok(address)
}

/// Codes the places of a stored address were picked with, by field of `form`. Sent along with the address, they have it checked as the
/// form of the site would.
///
/// # Errors
///
/// Database or settings failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-address
pub async fn stored_codes(
    store: &StoreId,
    locale: &Locale,
    form: Context,
    country: &str,
    meta: Option<&str>,
) -> laravel::Result<BTreeMap<String, String>> {
    let Some(meta) = meta.and_then(AddressMeta::from_json) else {
        return Ok(BTreeMap::new());
    };
    let context = AddressContext::load(store, locale.clone()).await?;
    let country = Some(country.trim()).filter(|country| !country.is_empty());
    Ok(codes(&field_set(&context, country, form).await?, Some(&meta)))
}

/// `GET /member/address/list`, oldest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-address
pub async fn index(customer: CurrentCustomer) -> laravel::Result<Json<Value>> {
    let id = customer.account()?.id;
    Ok(data(addresses(&id, &default_address(&id).await?).await?))
}

/// Address `id` of customer `owner` as the book shows it.
async fn told(owner: &str, id: &str) -> laravel::Result<Value> {
    addresses(owner, &default_address(owner).await?)
        .await?
        .into_iter()
        .find(|address| address["id"] == id)
        .ok_or_else(|| ApiFailure::NOT_FOUND.into_error())
}

/// Saves `posted` as a new address of `record`, or over `row`; returns its id.
async fn save(
    posted: &Posted,
    record: &CustomerRecord,
    row: Option<&AddressRow>,
    locale: Locale,
) -> laravel::Result<String> {
    let store = store_of(record);
    let set = field_set_for(&store).await?;
    let stored = |pick: fn(&AddressRow) -> Option<&str>| row.and_then(pick);
    let kana = set.name_kana.required;
    let input = AddressSave {
        first_name: posted.text("first_name"),
        last_name: posted.over(
            "last_name",
            set.last_name.required,
            stored(|row| row.last_name.as_deref()),
        ),
        kana: Some((
            posted.over("first_name_kana", kana, stored(|row| row.first_name_kana.as_deref())),
            posted.over("last_name_kana", kana, stored(|row| row.last_name_kana.as_deref())),
        )),
        phone: posted.over("phone", set.phone.required, stored(|row| row.phone.as_deref())),
        by_shopper: true,
        address: address_over(
            posted,
            &store,
            &locale,
            Context::AddressBook,
            &row.map(AddressRow::address).unwrap_or_default(),
            row.and_then(|row| row.address_meta.as_deref()),
        )
        .await?,
        locale,
    };
    let id = match customer_address::save(record, row.map(|row| row.id.as_str()), &input).await? {
        Ok(id) => id,
        Err(problems) => return Err(refused(&problems).await?),
    };
    if posted.ticked("default") {
        // WHY ignored: the only refusal is an address deleted meanwhile, which then is no default either.
        let _ = customer_address::set_default(record, &id).await?;
    }
    Ok(id)
}

/// `POST /member/address`.
///
/// # Errors
///
/// Field errors, `address` when the book is full; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-address
pub async fn store(customer: CurrentCustomer, request: Request) -> laravel::Result<Response> {
    let account = customer.account()?;
    let locale = speak(&request).await?;
    let posted = sent(&request)?;
    let record = record_of(&account).await?;
    let id = save(&posted, &record, None, locale).await?;
    Ok(data(told(&account.id, &id).await?).into_response().with_status(201))
}

/// Address `id` of `record`, or `404` as for one that does not exist.
async fn own(record: &CustomerRecord, id: &str) -> laravel::Result<AddressRow> {
    // WHY: PostgreSQL refuses a text with this character, and no id has one.
    let row = if id.contains('\0') {
        None
    } else {
        customer_address::find(record, id).await?
    };
    row.ok_or_else(|| ApiFailure::NOT_FOUND.into_error())
}

/// `PUT /member/address/{id}`.
///
/// # Errors
///
/// `404` for an address of somebody else; field errors; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-address
pub async fn update(
    customer: CurrentCustomer,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let account = customer.account()?;
    let locale = speak(&request).await?;
    let posted = sent(&request)?;
    let record = record_of(&account).await?;
    let row = own(&record, &id).await?;
    let id = save(&posted, &record, Some(&row), locale).await?;
    Ok(data(told(&account.id, &id).await?))
}

/// `DELETE /member/address/{id}`. The address the customer usually ships to stays until another one takes its place.
///
/// # Errors
///
/// `404` for an address of somebody else; `422` for the default one; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-address
pub async fn destroy(
    customer: CurrentCustomer,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let account = customer.account()?;
    speak(&request).await?;
    let record = record_of(&account).await?;
    let row = own(&record, &id).await?;
    if row.id == record.address_id {
        return Err(refused_field("address", "customer.address_default_kept").await?);
    }
    match customer_address::delete(&record, &row.id).await? {
        Ok(()) => Ok(data(json!({ "deleted": true }))),
        Err(_) => Err(refused_field("address", "customer.address_last").await?),
    }
}
