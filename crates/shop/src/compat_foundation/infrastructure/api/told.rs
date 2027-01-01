//! What a customer reads about themselves, and how a refused form is told to an application.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-customer-profile
// @aidlc-story US-CMP-api-customer-address
// @aidlc-story US-CMP-api-customer-email-verification
// @aidlc-story US-CMP-api-public-field-allowlist
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use std::collections::HashMap;

use gp247_core::admin_shell::application::translator::translator;
use gp247_core::compat_foundation::application::api::reading::records;
use gp247_core::compat_foundation::application::api::resource::{Selection, View};
use gp247_core::compat_foundation::infrastructure::api::handlers::reading::languages;
use gp247_core::compat_foundation::infrastructure::translations::{CoreTranslations, set_current_locale};
use gp247_core::kernel::Locale;
use laravel::axum::extract::Query as UriQuery;
use laravel::db::{self, col};
use laravel::http::Request;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use crate::compat_foundation::application::api::resources::{CUSTOMER, CUSTOMER_ADDRESS};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};
use crate::shop_admin::infrastructure::handlers::common::rule_message;
use crate::storefront::application::customer_auth::account::CustomerAccount;
use crate::storefront::application::customer_auth::verification::must_confirm;
use crate::storefront::infrastructure::forms::Posted;
use crate::storefront::infrastructure::routes;

/// A customer reads one record of their own.
const OWN: View = View {
    admin: false,
    detail: true,
};

/// What the query of `request` says under `name`.
pub fn asked(request: &Request, name: &str) -> Option<String> {
    UriQuery::<HashMap<String, String>>::try_from_uri(request.uri())
        .ok()
        .and_then(|UriQuery(mut sent)| sent.remove(name))
}

/// Speaks the language `request` asks for with `lang`, else that of the store, in the messages of this request.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-query-parameters
pub async fn speak(request: &Request) -> laravel::Result<Locale> {
    let asked = asked(request, "lang");
    let (_, locale) = languages(&routes::store(), asked.as_deref()).await?;
    set_current_locale(&locale);
    if let Err(error) = laravel::resolve::<CoreTranslations>().await?.refresh().await {
        // WHY not refused: the messages are then those of a moment ago, or their names.
        tracing::warn!(%error, "translations not refreshed; answering with the previous ones");
    }
    Ok(locale)
}

/// Name of the group an application sends custom fields under.
pub const FIELDS: &str = "fields";

/// What `request` sent. A list or an object where one value belongs is refused: read as nothing, it would clear the field.
///
/// # Errors
///
/// Field errors; `400` for a body that cannot be read.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-error-contract
pub fn sent(request: &Request) -> laravel::Result<Posted> {
    let posted = Posted::read(request)?;
    let wrong = posted.not_single(FIELDS);
    if wrong.is_empty() {
        return Ok(posted);
    }
    let mut invalid = InvalidInput::new();
    for field in wrong {
        invalid.add(field, "This field must be a single value.");
    }
    Err(invalid.into())
}

/// `problems` as the errors of a request, under the names the fields were sent with.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-error-contract
pub async fn refused(problems: &[CatalogProblem]) -> laravel::Result<laravel::Error> {
    let texts = translator().await?;
    let mut invalid = InvalidInput::new();
    for problem in problems {
        let field = match (&problem.rule, problem.field.as_str()) {
            (CatalogRule::BookFull { .. }, _) => "address".to_owned(),
            (_, "current_password") => "password_old".to_owned(),
            (_, field) => match field.strip_prefix("custom_fields.") {
                Some(code) => format!("{FIELDS}.{code}"),
                None => field.strip_prefix("address.").unwrap_or(field).to_owned(),
            },
        };
        invalid.add(field.as_str(), rule_message(&problem.rule, &texts));
    }
    Ok(laravel::Error::from(invalid))
}

/// The refusal of one field, in the words of translation `key`.
///
/// # Errors
///
/// Container failures.
pub async fn refused_field(field: &str, key: &str) -> laravel::Result<laravel::Error> {
    let mut invalid = InvalidInput::new();
    invalid.add(field, translator().await?.get(key, &[]));
    Ok(laravel::Error::from(invalid))
}

/// Customer `id` as they see themselves.
///
/// # Errors
///
/// `404` when the account is gone; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-profile
pub async fn customer(id: &str) -> laravel::Result<Value> {
    let row = db::table(CUSTOMER.table).filter(col("id").eq(id)).limit(1);
    let found = records(&CUSTOMER, &Selection::all(&CUSTOMER, OWN), row, &Locale::fallback()).await?;
    found
        .into_iter()
        .next()
        .map(|record| record.into_json())
        .ok_or_else(|| laravel::abort(404))
}

/// `account` as they see themselves, with the state of their address of e-mail and the address they usually ship to.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-email-verification
pub async fn profile(account: &CustomerAccount) -> laravel::Result<Value> {
    let mut told = customer(&account.id).await?;
    let default = default_address(&account.id).await?;
    let address = addresses(&account.id, &default)
        .await?
        .into_iter()
        .find(|address| address["is_default"] == true);
    told["email_verified"] = json!(account.verified);
    told["email_verification_required"] = json!(must_confirm(account, &routes::store()).await?);
    told["default_address_id"] = json!((!default.is_empty()).then_some(default));
    told["default_address"] = json!(address);
    Ok(told)
}

/// Id of the address customer `id` usually ships to, blank for none.
///
/// # Errors
///
/// Database failures.
pub async fn default_address(id: &str) -> laravel::Result<String> {
    let default: Option<String> = db::table(CUSTOMER.table)
        .filter(col("id").eq(id))
        .value("address_id")
        .await?;
    Ok(default.unwrap_or_default())
}

/// The address book of customer `id`, oldest first; `default` is the one marked.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-address
pub async fn addresses(id: &str, default: &str) -> laravel::Result<Vec<Value>> {
    let rows = db::table(CUSTOMER_ADDRESS.table)
        .filter(col("customer_id").eq(id))
        .order_by(col("id").asc());
    let selection = Selection::all(&CUSTOMER_ADDRESS, OWN);
    let mut book = records(&CUSTOMER_ADDRESS, &selection, rows, &Locale::fallback()).await?;
    for address in &mut book {
        let is_default = address.id() == default;
        address.set("is_default", json!(is_default));
    }
    Ok(book.into_iter().map(|address| address.into_json()).collect())
}
