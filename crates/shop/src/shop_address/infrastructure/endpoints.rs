//! Read-only address data endpoints for forms that build dependent selects in the browser: the fields of a country,
//! the choices of one level and postcode results. Parameters are checked here; nothing about a customer is
//! returned; responses say how long the browser may reuse them (never `public`: storefront pages set a session).
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-data-endpoints
// @aidlc-story US-shop-address-dependent-select
// @aidlc-story US-shop-address-postcode-lookup
// @aidlc-adr ADR-shop-address-provider-fault-isolation

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::admin_locale::active_languages;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::kernel::locale::Locale;
use gp247_core::kernel::store_id::StoreId;
use laravel::prelude::*;
use serde_json::json;

use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::{self, country_codes};
use crate::shop_address::domain::field::Context;
use crate::shop_address::domain::resolution::clean_code;

/// Reuse window of field definitions.
const SCHEMA_CACHE: &str = "private, max-age=300";

/// Reuse window of option lists.
const OPTIONS_CACHE: &str = "private, max-age=3600";

/// Answers that must not be reused (lookups, fallbacks).
const NO_STORE: &str = "no-store";

/// Longest postcode accepted.
const POSTCODE_MAX: usize = 16;

/// Longest component key accepted.
const COMPONENT_MAX: usize = 40;

/// Query of the schema endpoint.
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
#[laravel::query]
pub struct SchemaQuery {
    country: Option<String>,
    lang: Option<String>,
    context: Option<String>,
}

/// Query of the options endpoint.
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
#[laravel::query]
pub struct OptionsQuery {
    country: Option<String>,
    lang: Option<String>,
    component: Option<String>,
    parent: Option<String>,
}

/// Query of the lookup endpoint.
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
#[laravel::query]
pub struct LookupQuery {
    country: Option<String>,
    lang: Option<String>,
    postcode: Option<String>,
}

/// `422` with the fields that are wrong.
fn invalid(context: &AddressContext, fields: &[&str]) -> Response {
    let message = context.trans("address.invalid_parameter", &[]);
    let errors: BTreeMap<&str, Vec<&str>> = fields.iter().map(|f| (*f, vec![message.as_str()])).collect();
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "message": message, "errors": errors })),
    )
        .into_response()
}

/// JSON with a cache policy.
fn cached(value: serde_json::Value, policy: &str) -> Response {
    Json(value).with_header("cache-control", policy).into_response()
}

/// Context of the request's store (resolved from the host), in the language asked by `lang` when it is an active
/// language of the site (S-Cart PHP `applyLocale`), else in the request's language.
async fn request_context(lang: Option<&str>) -> laravel::Result<AddressContext> {
    let store = current_store().unwrap_or_else(StoreId::root);
    let wanted = lang.map(str::trim).filter(|l| !l.is_empty() && l.len() <= 10);
    let locale = match wanted {
        Some(code) if active_languages().await?.iter().any(|l| l.code == code) => {
            Locale::parse(code).unwrap_or_else(|_| current_locale())
        }
        _ => current_locale(),
    };
    AddressContext::load(&store, locale).await
}

/// The country parameter as a code of the shop, `None` when missing or unknown.
async fn known_country(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let code = raw.unwrap_or_default().trim().to_uppercase();
    if code.len() != 2 || !code.chars().all(|c| c.is_ascii_uppercase()) {
        return Ok(None);
    }
    Ok(country_codes().await?.contains(&code).then_some(code))
}

/// Whether `component` has the shape of a component key.
fn component_key(raw: Option<&str>) -> Option<String> {
    let key = raw.unwrap_or_default().trim();
    let valid = !key.is_empty()
        && key.len() <= COMPONENT_MAX
        && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    valid.then(|| key.to_string())
}

/// Characters a postcode may hold: ASCII letters and digits, full-width digits and letters, dashes and the
/// spaces and postal mark Japanese input methods produce; the provider normalises them.
fn postcode_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(c, ' ' | '-' | '\u{3000}' | '\u{3012}')
        || ('\u{ff10}'..='\u{ff19}').contains(&c)
        || ('\u{ff21}'..='\u{ff3a}').contains(&c)
        || ('\u{ff41}'..='\u{ff5a}').contains(&c)
        || matches!(
            c,
            '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{30fc}' | '\u{ff0d}' | '\u{2500}'
        )
}

/// The postcode parameter when it has an acceptable shape.
fn postcode_value(raw: Option<&str>) -> Option<String> {
    let code = raw.unwrap_or_default().trim();
    let valid = !code.is_empty() && code.chars().count() <= POSTCODE_MAX && code.chars().all(postcode_char);
    valid.then(|| code.to_string())
}

/// `GET address/schema?country=&context=` — the fields of a country's address form.
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
pub async fn schema(Query(query): Query<SchemaQuery>) -> laravel::Result<Response> {
    let context = request_context(query.lang.as_deref()).await?;
    let country = known_country(query.country.as_deref()).await?;
    let form = match query.context.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        None => Some(Context::Checkout),
        Some(name) => Context::parse(name),
    };
    let (Some(country), Some(form)) = (country, form) else {
        return Ok(invalid(&context, &["country", "context"]));
    };
    let set = service::field_set(&context, Some(&country), form).await?;
    Ok(cached(serde_json::to_value(set.public())?, SCHEMA_CACHE))
}

/// `GET address/options?country=&component=&parent=` — choices of one level.
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
pub async fn options(Query(query): Query<OptionsQuery>) -> laravel::Result<Response> {
    let context = request_context(query.lang.as_deref()).await?;
    let country = known_country(query.country.as_deref()).await?;
    let component = component_key(query.component.as_deref());
    let parent_sent = query.parent.as_deref().is_some_and(|p| !p.trim().is_empty());
    let parent = query.parent.as_deref().and_then(clean_code);
    let (Some(country), Some(component)) = (country, component) else {
        return Ok(invalid(&context, &["country", "component"]));
    };
    if parent_sent && parent.is_none() {
        return Ok(invalid(&context, &["parent"]));
    }
    if let Some(served) = service::provider_for(&context, &country).await
        && served.schema.component(&component).is_none()
    {
        return Ok(invalid(&context, &["component"]));
    }
    let answer = service::options(&context, &country, &component, parent.as_deref()).await;
    let policy = if answer.fallback { NO_STORE } else { OPTIONS_CACHE };
    Ok(cached(serde_json::to_value(answer)?, policy))
}

/// `GET address/lookup?country=&postcode=` — addresses of a postcode.
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-postcode-lookup
pub async fn lookup(Query(query): Query<LookupQuery>) -> laravel::Result<Response> {
    let context = request_context(query.lang.as_deref()).await?;
    let country = known_country(query.country.as_deref()).await?;
    let postcode = postcode_value(query.postcode.as_deref());
    let (Some(country), Some(postcode)) = (country, postcode) else {
        return Ok(invalid(&context, &["country", "postcode"]));
    };
    let answer = service::lookup(&context, &country, &postcode).await;
    Ok(cached(serde_json::to_value(answer)?, NO_STORE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_are_checked_by_shape() {
        assert_eq!(component_key(Some(" ward ")).as_deref(), Some("ward"));
        assert_eq!(component_key(Some("ward;drop")), None);
        assert_eq!(component_key(Some("sub-district")).as_deref(), Some("sub-district"));
        assert_eq!(component_key(Some(&"a".repeat(41))), None);
        assert_eq!(component_key(None), None);
        assert_eq!(postcode_value(Some("100-0001")).as_deref(), Some("100-0001"));
        assert_eq!(
            postcode_value(Some("〒１００－０００１")).as_deref(),
            Some("〒１００－０００１")
        );
        assert_eq!(postcode_value(Some("<b>1</b>")), None);
        assert_eq!(postcode_value(Some("'1")), None);
        assert_eq!(postcode_value(Some(&"1".repeat(17))), None);
        assert_eq!(postcode_value(Some("  ")), None);
    }
}
