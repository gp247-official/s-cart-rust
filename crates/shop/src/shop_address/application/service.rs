//! Address service: picks the provider of a country, calls it under a time limit with failures turned into the
//! free-text fallback, resolves form fields, lists options, looks postcodes up and checks submitted addresses
//! before they are written (S-Cart PHP `AddressForm` + `AddressService`).
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-story US-shop-address-server-normalize
// @aidlc-story US-shop-address-structured-meta
// @aidlc-story US-shop-address-free-text-fallback
// @aidlc-adr ADR-shop-address-provider-fault-isolation
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use gp247_core::admin_shell::domain::text::plain_text;
use laravel::db;
use laravel::time::ExactDuration;
use serde::{Deserialize, Serialize};

use super::context::AddressContext;
use super::providers::{AddressProviderEntry, pick};
use crate::shop_address::contract::{
    AddressComponent, AddressOption, AddressSchema, AddressSuggestion, ComponentKind, NormalizedAddress, ProviderError,
};
use crate::shop_address::domain::field::{AddressField, AddressFieldSet, Context};
use crate::shop_address::domain::form::{FormInput, ServedProvider, clean_country, effective_country, resolve};
use crate::shop_address::domain::mapping::{EffectiveMapping, StoredMapping, config_key, effective};
use crate::shop_address::domain::resolution::{
    self, AddressData, AddressInput, AddressResolution, META_COLUMN, Texts, address_changed, sent_address_field,
    sent_mapped_field, submitted_components,
};
use crate::shop_address::domain::switches::switches;

/// The provider serving one country for the store, with its schema and mapping.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
#[derive(Clone)]
pub struct CountryProvider {
    /// Registry entry.
    pub entry: AddressProviderEntry,
    /// Schema of the country.
    pub schema: AddressSchema,
    /// Mapping in force.
    pub mapping: EffectiveMapping,
}

impl CountryProvider {
    /// Domain view of the provider.
    pub fn served(&self) -> ServedProvider<'_> {
        ServedProvider {
            id: &self.entry.id,
            schema: &self.schema,
            lists: self.entry.provider.options().is_some(),
            lookups: self.entry.provider.postcode().is_some(),
            mapping: &self.mapping,
        }
    }
}

/// Answer of the options endpoint.
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionsAnswer {
    /// Choices.
    pub options: Vec<AddressOption>,
    /// Whether the provider failed (the field becomes free text).
    pub fallback: bool,
}

/// Answer of the postcode endpoint.
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupAnswer {
    /// Results.
    pub suggestions: Vec<AddressSuggestion>,
    /// Whether the provider failed.
    pub fallback: bool,
}

/// Runs `future` of `provider` in its own task under the configured time limit; an error, a panic or a timeout is
/// logged (throttled) and becomes `None`.
///
/// AI-DLC: unit shop-address · story US-shop-address-free-text-fallback
pub async fn guarded<T, F>(context: &AddressContext, provider: &str, method: &'static str, future: F) -> Option<T>
where
    T: Send + 'static,
    F: Future<Output = Result<T, ProviderError>> + Send + 'static,
{
    let limit = ExactDuration::from(Duration::from_millis(context.limits().timeout_ms));
    let handle = laravel::task::spawn(future);
    let abort = handle.abort_handle();
    let failure = match laravel::task::timeout(limit, handle).await {
        Ok(Ok(Ok(value))) => return Some(value),
        Ok(Ok(Err(error))) => error.0,
        Ok(Err(_)) => "panicked".to_string(),
        Err(_) => {
            // WHY: a timed-out task keeps running when its handle is dropped; a hanging provider would pile them up.
            abort.abort();
            "timed out".to_string()
        }
    };
    context.providers().report(provider, method, &failure);
    None
}

/// The stored mapping of `country` for the store (store row, else GLOBAL).
fn stored_mapping(context: &AddressContext, country: &str) -> Option<StoredMapping> {
    context
        .config(&config_key(country))
        .and_then(|raw| StoredMapping::parse(&raw))
}

/// Schema of `country` from `entry`, once per request; a failing or empty schema means "no provider".
async fn schema_of(context: &AddressContext, entry: &AddressProviderEntry, country: &str) -> Option<AddressSchema> {
    let key = (entry.id.clone(), country.to_string());
    if let Some(memo) = context.memo_schema(key.clone()) {
        return memo;
    }
    let provider = Arc::clone(&entry.provider);
    let wanted = country.to_string();
    let schema = guarded(
        context,
        &entry.id,
        "schema",
        async move { provider.schema(&wanted).await },
    )
    .await
    .filter(|s| !s.components.is_empty() && s.country.eq_ignore_ascii_case(country));
    context.remember_schema(key, schema.clone());
    schema
}

/// The provider serving `country` for the store, `None` when none runs or its schema failed.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
pub async fn provider_for(context: &AddressContext, country: &str) -> Option<CountryProvider> {
    let country = clean_country(Some(country))?;
    let stored = stored_mapping(context, &country);
    let entry = pick(context.running(), &country, stored.as_ref().and_then(|s| s.provider()))?.clone();
    let schema = schema_of(context, &entry, &country).await?;
    let mapping = effective(stored.as_ref(), &schema, &entry.id);
    Some(CountryProvider { entry, schema, mapping })
}

/// Country codes of the shop (`gp247_admin_country`).
///
/// # Errors
///
/// Database failures.
pub async fn country_codes() -> laravel::Result<Vec<String>> {
    #[derive(db::FromRow)]
    struct Row {
        code: String,
    }
    let rows: Vec<Row> = db::query!("SELECT code FROM gp247_admin_country ORDER BY code")
        .select_as()
        .await?;
    Ok(rows.into_iter().map(|r| r.code).collect())
}

/// The fields and rules of an address form for the store, `country` and `context`.
///
/// # Errors
///
/// Database failures reading the country list.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
pub async fn field_set(
    context: &AddressContext,
    country: Option<&str>,
    form: Context,
) -> laravel::Result<AddressFieldSet> {
    let switches = switches(|key| context.config(key), form);
    let shows = |name: &str| switches.get(name).is_some_and(|s| s.show);
    let served = context.served();
    let country = effective_country(country, shows("country"), &served);
    let provider = match &country {
        Some(code) => provider_for(context, code).await,
        None => None,
    };
    let mut postcode_first = false;
    if shows("postcode") {
        // WHY: only providers that resolve postcodes can move the field; others need no schema call.
        let lookup_countries: BTreeSet<String> = context
            .running()
            .iter()
            .filter(|p| p.provider.postcode().is_some())
            .flat_map(|p| p.provider.countries().iter().map(|c| c.to_uppercase()))
            .collect();
        for code in &lookup_countries {
            if provider_for(context, code)
                .await
                .is_some_and(|p| p.served().looks_up_postcodes())
            {
                postcode_first = true;
                break;
            }
        }
    }
    // WHY: the country rule is the only one needing the country list; a form without it costs no query.
    let codes = if shows("country") {
        country_codes().await?
    } else {
        Vec::new()
    };
    let label = |name: &str, component: Option<&AddressComponent>| {
        component
            .and_then(|c| context.text(&c.label_key))
            .unwrap_or_else(|| context.trans(&format!("{}.{name}", form.label_group()), &[]))
    };
    Ok(resolve(
        &FormInput {
            store_id: context.store().as_str(),
            context: form,
            country: country.as_deref(),
            switches: &switches,
            served: &served,
            provider: provider.as_ref().map(CountryProvider::served),
            postcode_first,
            country_codes: &codes,
        },
        label,
    ))
}

/// Choices of `component` under `parent` for `country`; empty lists are not cached so made-up parents cannot fill
/// the cache.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
pub async fn options(context: &AddressContext, country: &str, component: &str, parent: Option<&str>) -> OptionsAnswer {
    let empty = OptionsAnswer {
        options: Vec::new(),
        fallback: false,
    };
    let Some(served) = provider_for(context, country).await else {
        return empty;
    };
    let Some(definition) = served
        .schema
        .component(component)
        .filter(|c| c.kind == ComponentKind::List)
    else {
        return empty;
    };
    if served.entry.provider.options().is_none() {
        return empty;
    }
    // WHY: a root level has no parent, so a parent sent for it is dropped (it would only multiply cache keys);
    // a child level without its parent has nothing to list.
    let parent = match definition.parent {
        None => None,
        Some(_) => match parent.map(str::trim).filter(|p| !p.is_empty()) {
            Some(code) => Some(code.to_string()),
            None => return empty,
        },
    };
    let key = format!(
        "gp247_address_options|{}|{}|{}|{}|{}|{}",
        served.entry.id,
        served.schema.country,
        served.schema.data_version,
        component,
        parent.as_deref().unwrap_or_default(),
        context.locale().as_str()
    );
    match laravel::cache::get::<Vec<AddressOption>>(&key).await {
        Ok(Some(cached)) => {
            return OptionsAnswer {
                options: cached,
                fallback: false,
            };
        }
        Ok(None) => {}
        Err(error) => tracing::debug!(%error, "address option cache unreadable; asking the provider"),
    }
    let provider = Arc::clone(&served.entry.provider);
    let (country, component, locale) = (
        served.schema.country.clone(),
        component.to_string(),
        context.locale().as_str().to_string(),
    );
    let call = async move {
        match provider.options() {
            Some(lists) => lists.options(&country, &component, parent.as_deref(), &locale).await,
            None => Ok(Vec::new()),
        }
    };
    let Some(options) = guarded(context, &served.entry.id, "options", call).await else {
        return OptionsAnswer {
            options: Vec::new(),
            fallback: true,
        };
    };
    if !options.is_empty() {
        let ttl = ExactDuration::from(Duration::from_secs(context.limits().cache_ttl_secs));
        if let Err(error) = laravel::cache::put(&key, &options, ttl).await {
            tracing::debug!(%error, "address options not cached");
        }
    }
    OptionsAnswer {
        options,
        fallback: false,
    }
}

/// Addresses matching `postcode` in `country`.
///
/// AI-DLC: unit shop-address · story US-shop-address-postcode-lookup
pub async fn lookup(context: &AddressContext, country: &str, postcode: &str) -> LookupAnswer {
    let empty = LookupAnswer {
        suggestions: Vec::new(),
        fallback: false,
    };
    let postcode = postcode.trim().to_string();
    let Some(served) = provider_for(context, country).await else {
        return empty;
    };
    if postcode.is_empty() || served.entry.provider.postcode().is_none() {
        return empty;
    }
    let provider = Arc::clone(&served.entry.provider);
    let (country, locale) = (served.schema.country.clone(), context.locale().as_str().to_string());
    let call = async move {
        match provider.postcode() {
            Some(resolver) => resolver.lookup(&country, &postcode, &locale).await,
            None => Ok(Vec::new()),
        }
    };
    match guarded(context, &served.entry.id, "lookup", call).await {
        Some(suggestions) => LookupAnswer {
            suggestions,
            fallback: false,
        },
        None => LookupAnswer {
            suggestions: Vec::new(),
            fallback: true,
        },
    }
}

/// The verdict on `input` for the field set `set`; a failing provider accepts the address as typed (no codes),
/// even when matching is strict.
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
pub async fn normalize(context: &AddressContext, set: &AddressFieldSet, input: &AddressInput) -> AddressResolution {
    let Some(country) = set.country.as_deref().filter(|_| set.has_provider()) else {
        return AddressResolution::default();
    };
    let Some(served) = provider_for(context, country).await else {
        return AddressResolution::default();
    };
    let submitted = submitted_components(set, input);
    if submitted.is_empty() {
        return AddressResolution::default();
    }
    let provider = Arc::clone(&served.entry.provider);
    let (country, locale, components) = (
        served.schema.country.clone(),
        context.locale().as_str().to_string(),
        submitted.clone(),
    );
    let call = async move { provider.normalize(&country, &components, &locale).await };
    let Some(normalized) = guarded(context, &served.entry.id, "normalize", call).await else {
        return AddressResolution::default();
    };
    verdict(context, set, &served.schema, input, &submitted, &normalized)
}

/// Renders the texts of the verdict and applies it.
fn verdict(
    context: &AddressContext,
    set: &AddressFieldSet,
    schema: &AddressSchema,
    input: &AddressInput,
    submitted: &BTreeMap<String, crate::shop_address::contract::ComponentInput>,
    normalized: &NormalizedAddress,
) -> AddressResolution {
    let not_in_list =
        |field: &AddressField| context.trans("customer.address_not_in_list", &[("attribute", field.label.as_str())]);
    let provider_message =
        |key: &str, field: &AddressField| context.text(key).map_or_else(|| not_in_list(field), |t| plain_text(&t));
    let clean = |text: &str| plain_text(text);
    let texts = Texts {
        not_in_list: &not_in_list,
        provider_message: &provider_message,
        clean: &clean,
    };
    resolution::resolve(set, schema, input, submitted, normalized, &texts)
}

/// Applies the address checks to `data` about to be written: official names and `address_meta` on success,
/// per-field messages when the address is refused. `current` holds the stored address when editing: an edit that
/// leaves the address block untouched is not checked again.
///
/// # Errors
///
/// Field => message when the address is refused.
///
/// AI-DLC: unit shop-address · story US-shop-address-structured-meta
pub async fn apply_to(
    context: &AddressContext,
    set: &AddressFieldSet,
    input: &AddressInput,
    mut data: AddressData,
    current: Option<&BTreeMap<String, String>>,
) -> Result<AddressData, BTreeMap<String, String>> {
    if current.is_some_and(|c| !address_changed(input, c)) {
        return Ok(data);
    }
    // WHY: codes belong to one country; a country change without new codes must not keep the old ones.
    let country_changed = input
        .get("country")
        .is_some_and(|sent| current.is_none_or(|c| c.get("country").map(|v| v.trim()) != Some(sent.trim())));
    if !set.has_provider() {
        // WHY: on a shop using address providers, an address moved to an unserved country keeps no old codes.
        if (sent_address_field(input) || country_changed) && !context.served().is_empty() {
            data.insert(META_COLUMN.to_string(), None);
        }
        return Ok(data);
    }
    if !sent_mapped_field(set, input) {
        if country_changed {
            data.insert(META_COLUMN.to_string(), None);
        }
        return Ok(data);
    }
    let resolution = normalize(context, set, input).await;
    if resolution.passes() {
        Ok(resolution.apply_to(data))
    } else {
        Err(resolution.errors)
    }
}
