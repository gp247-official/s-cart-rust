//! `PATCH /api/v2/core/product/{id}`: the price, the cost and whether a product is on sale, as an ERP keeps them.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-product-fields

use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::api_sync::infrastructure::writing::{Key, only, sent, write_once};
use gp247_core::compat_foundation::infrastructure::api::handlers::reading::detail;
use laravel::http::Response;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use serde_json::{Map, Value};

use super::fields::{Writer, amount, whole, wrong};
use crate::compat_foundation::infrastructure::api::Products;
use crate::compat_foundation::infrastructure::api::told::refused;
use crate::shop_admin::application::gates::product_gates;
use crate::shop_admin::application::product::fields::{FieldChange, change_fields};
use crate::shop_admin::domain::field_gates::{FieldGates, GatedField};
use crate::shop_admin::domain::problems::CatalogProblem;
use crate::shop_admin::domain::product_numbers::money;

/// Table of the products.
pub const TABLE: &str = "gp247_shop_product";

/// The amount `name` of `sent`, under the rule of the product form.
async fn price(sent: &Map<String, Value>, name: &str) -> laravel::Result<Option<Decimal>> {
    let Some(asked) = amount(sent, name)? else {
        return Ok(None);
    };
    match money(&asked.to_string(), true) {
        Ok(price) => Ok(Some(price)),
        Err(rule) => Err(refused(&[CatalogProblem::new(name, rule)]).await?),
    }
}

/// What `sent` changes, in a store whose product form has the fields `gates` leaves on.
async fn change(sent: &Map<String, Value>, gates: &FieldGates) -> laravel::Result<FieldChange> {
    let known: Vec<&str> = [("price", GatedField::Price), ("cost", GatedField::Cost)]
        .into_iter()
        .filter(|(_, field)| gates.enabled(*field))
        .map(|(name, _)| name)
        .chain(["status"])
        .collect();
    only(sent, &known)?;
    // WHY: a tool that sends nothing where it means a price would take the answer for a price that was written.
    if let Some(name) = known.iter().find(|name| sent.get(**name).is_some_and(Value::is_null)) {
        return Err(wrong(*name, "Send a value, or leave this field out."));
    }
    let status = match whole(sent, "status")? {
        None => None,
        Some(0) => Some(false),
        Some(1) => Some(true),
        Some(_) => return Err(wrong("status", "The status is 0 or 1.")),
    };
    let change = FieldChange {
        price: price(sent, "price").await?,
        cost: price(sent, "cost").await?,
        status,
    };
    if change == FieldChange::default() {
        return Err(wrong("body", &format!("Send at least one of: {}.", known.join(", "))));
    }
    Ok(change)
}

/// `PATCH /product/{id}`.
///
/// # Errors
///
/// `404`, field errors (a field that is not written here, or that the store switched off, is one), those of [`write_once`]; database
/// failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-product-fields
pub async fn update(
    Authenticated(user): Authenticated<AdminUser>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let (sent, writer) = (sent(&request)?, Writer::of(user, &request)?);
    write_once(&request, Key::Optional, &sent, || {
        Box::pin(async {
            let context = writer.on(TABLE, &id).await?;
            let change = change(&sent, &product_gates(&context.store).await?).await?;
            if let Err(problems) = change_fields(&context, &id, &change).await? {
                return Err(refused(&problems).await?);
            }
            detail::<Products, true>(&request, &id).await
        })
    })
    .await
}
