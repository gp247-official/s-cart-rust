//! Data of the storefront address block (`common/shop_address_fields.html`, S-Cart PHP `AddressBlock`): the visible fields,
//! current values, codes from the stored `address_meta`, root lists printed server-side (usable without
//! JavaScript), texts and the endpoint and script URLs. The view holds no logic.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-dependent-select
// @aidlc-story US-shop-address-free-text-fallback
// @aidlc-adr ADR-shop-address-form-block-react-jinja

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::options;
use crate::shop_address::domain::field::{AddressFieldSet, InputKind};
use crate::shop_address::domain::resolution::AddressMeta;

/// What a form passes to the block.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
pub struct BlockInput<'a> {
    /// Resolved fields.
    pub set: &'a AddressFieldSet,
    /// Current values (field => name).
    pub values: &'a BTreeMap<String, String>,
    /// Stored codes of the address being edited.
    pub meta: Option<&'a AddressMeta>,
    /// Field => message from the last submission.
    pub errors: &'a BTreeMap<String, String>,
    /// `<area>` of the `data-testid` values (`<area>-address-<field>`).
    pub area: &'a str,
}

/// Base URL of the storefront address endpoints (under the shop prefix).
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
pub fn endpoint_base() -> String {
    let prefix = laravel::config().section::<crate::ShopConfig>().route_prefix.clone();
    let prefix = prefix.trim_matches('/');
    if prefix.is_empty() {
        "/address".to_string()
    } else {
        format!("/{prefix}/address")
    }
}

/// Texts of the block in the context's language.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
pub fn block_texts(context: &AddressContext) -> Value {
    json!({
        "search": context.trans("customer.address_search", &[]),
        "noMatch": context.trans("customer.address_no_match", &[]),
        "lookup": context.trans("customer.address_lookup", &[]),
        "lookupChoose": context.trans("customer.address_lookup_choose", &[]),
        "lookupNone": context.trans("customer.address_lookup_none", &[]),
        "lookupFallback": context.trans("customer.address_lookup_fallback", &[]),
        "unmatched": context.trans("customer.address_unmatched", &[]),
    })
}

/// A country of the shop offered by the country field.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
#[derive(Debug, Clone, serde::Serialize, laravel::db::FromRow)]
pub struct CountryChoice {
    /// ISO code (the submitted value).
    pub code: String,
    /// Name shown.
    pub name: String,
}

/// Countries of the shop, by name.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
pub async fn shop_countries() -> laravel::Result<Vec<CountryChoice>> {
    laravel::db::query!("SELECT code, name FROM gp247_admin_country ORDER BY name, code")
        .select_as::<CountryChoice>()
        .await
}

/// Field => code from the stored codes, only when they come from the provider and country of the form now.
pub fn codes(set: &AddressFieldSet, meta: Option<&AddressMeta>) -> BTreeMap<String, String> {
    let Some(meta) = meta.filter(|m| {
        set.provider.as_deref() == Some(m.provider.as_str()) && set.country.as_deref() == Some(m.country.as_str())
    }) else {
        return BTreeMap::new();
    };
    set.mapped()
        .filter_map(|field| {
            let component = field.component.as_deref()?;
            let code = meta.components.get(component)?.code.clone();
            Some((field.name.clone(), code))
        })
        .collect()
}

/// The block data of a form.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
///
/// # Errors
///
/// Database failures reading the country list.
pub async fn build(context: &AddressContext, input: &BlockInput<'_>) -> laravel::Result<Value> {
    let set = input.set;
    let mut root_options = BTreeMap::new();
    if let Some(country) = set.country.as_deref().filter(|_| set.has_provider()) {
        for field in set
            .mapped()
            .filter(|f| f.input == InputKind::Select && f.parent_field.is_none())
        {
            let Some(component) = field.component.as_deref() else {
                continue;
            };
            let answer = options(context, country, component, None).await;
            if !answer.fallback {
                root_options.insert(field.name.clone(), answer.options);
            }
        }
    }
    let countries = if set.field("country").is_some_and(|f| f.show) {
        shop_countries().await?
    } else {
        Vec::new()
    };
    let public = set.public();
    let texts = block_texts(context);
    let endpoint = endpoint_base();
    Ok(json!({
        "area": input.area,
        "countries": countries,
        "fields": public.fields,
        "values": input.values,
        "codes": codes(set, input.meta),
        "errors": input.errors,
        "root_options": root_options,
        "texts": texts,
        "script": laravel::url::vendor_asset("shop", "address.js"),
        "config": {
            "country": set.country,
            "context": set.context.as_str(),
            "endpoint": endpoint,
            "locale": context.locale().as_str(),
            "fields": public.fields,
            "root_options": root_options,
            "texts": texts,
        },
    }))
}
