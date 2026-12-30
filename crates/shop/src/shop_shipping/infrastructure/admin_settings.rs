//! The Shipping tab of the configuration hub (`shop::shipping/Settings`, S-Cart PHP `ShopConfigForm::shippingPanel`):
//! status with the carriers running for the store and what is still missing, the pick-up address — from the address
//! catalogue of its country when a provider serves it, with the codes kept in `shipping_origin_meta` — the default
//! parcel weight and tracking/COD settings, per store (ADR-shop-shipping-settings-tab-and-origin).
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-origin-config
// @aidlc-story US-shop-shipping-readiness-check
// @aidlc-story US-shop-shipping-address-codes
// @aidlc-adr ADR-shop-shipping-settings-tab-and-origin

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::config_form::{save, view};
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigSection, FieldKind};
use gp247_core::admin_shell::domain::registry::ConfigTab;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::handlers::config::{rule_message, visible_tabs};
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::{apply_to, field_set};
use crate::shop_address::domain::field::Context;
use crate::shop_address::domain::resolution::{AddressData, AddressInput, META_COLUMN};
use crate::shop_address::infrastructure::block::{block_texts, endpoint_base, shop_countries};
use crate::shop_shipping::application::settings::{
    PLUGINS_PATH, SHIPPING_TAB_PATH, StoreSettings, admin_url, readiness_view,
};
use crate::shop_shipping::application::shipments::bookable;
use crate::shop_shipping::domain::settings::{
    self as keys, COD_AUTO_RECORD, CONFIG_CODE, CONFIG_GROUP, DEFAULT_WEIGHT, ORIGIN_ADDRESS, ORIGIN_COUNTRY,
    ORIGIN_DISTRICT, ORIGIN_META, ORIGIN_NAME, ORIGIN_PHONE, ORIGIN_PROVINCE, ORIGIN_WARD, SYNC_INTERVAL, USE_SHIPPING,
    USE_SHIPPING_CODE,
};

/// Key of the tab.
pub const TAB_KEY: &str = "shipping";

/// Pick-up keys ↔ address form fields.
const ORIGIN_FIELDS: [(&str, &str); 4] = [
    (ORIGIN_PROVINCE, "city"),
    (ORIGIN_DISTRICT, "district"),
    (ORIGIN_WARD, "ward"),
    (ORIGIN_ADDRESS, "address1"),
];

/// The tab of the hub.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub fn tab() -> ConfigTab {
    ConfigTab::new(TAB_KEY, "admin.shop.config_shipping", SHIPPING_TAB_PATH).order(40)
}

/// The settings saved by the tab, scoped to the store (store rows over GLOBAL).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub fn form_spec() -> ConfigFormSpec {
    let text = |max| FieldKind::Text { max };
    ConfigFormSpec::new(TAB_KEY, "admin.shop.config_shipping", CONFIG_CODE)
        .group(CONFIG_GROUP)
        .section(
            ConfigSection::new("status", "admin.shipping.status").field(
                ConfigField::bool(USE_SHIPPING, "admin.shipping.enable")
                    .code(USE_SHIPPING_CODE)
                    .hint("admin.shipping.hint_use_shipping"),
            ),
        )
        .section(
            ConfigSection::new("origin", "admin.shipping.group_origin")
                .hint("admin.shipping.group_origin_intro")
                .field(
                    ConfigField::new(ORIGIN_NAME, "admin.shipping.origin_name", text(100))
                        .hint("admin.shipping.hint_shipping_origin_name"),
                )
                .field(
                    ConfigField::new(ORIGIN_PHONE, "admin.shipping.origin_phone", text(keys::PHONE_MAX))
                        .hint("admin.shipping.hint_shipping_origin_phone"),
                )
                .field(
                    ConfigField::new(ORIGIN_COUNTRY, "admin.shipping.origin_country", text(2))
                        .default_value("VN")
                        .hint("admin.shipping.hint_shipping_origin_country"),
                )
                .field(
                    ConfigField::new(ORIGIN_PROVINCE, "admin.shipping.origin_province", text(100))
                        .hint("admin.shipping.hint_shipping_origin_province"),
                )
                .field(
                    ConfigField::new(ORIGIN_WARD, "admin.shipping.origin_ward", text(100))
                        .hint("admin.shipping.hint_shipping_origin_ward"),
                )
                .field(
                    ConfigField::new(ORIGIN_DISTRICT, "admin.shipping.origin_district", text(100))
                        .hint("admin.shipping.hint_shipping_origin_district"),
                )
                .field(
                    ConfigField::new(ORIGIN_ADDRESS, "admin.shipping.origin_address", text(255))
                        .hint("admin.shipping.hint_shipping_origin_address"),
                )
                .field(
                    ConfigField::new(
                        ORIGIN_META,
                        "admin.shipping.origin_meta",
                        FieldKind::Textarea { max: 4000 },
                    )
                    .verbatim(),
                ),
        )
        .section(
            ConfigSection::new("parcel", "admin.shipping.group_parcel").field(
                ConfigField::new(
                    DEFAULT_WEIGHT,
                    "admin.shipping.default_weight",
                    FieldKind::Number {
                        min: keys::WEIGHT_RANGE.0,
                        max: keys::WEIGHT_RANGE.1,
                    },
                )
                .default_value("500")
                .hint("admin.shipping.hint_shipping_default_weight"),
            ),
        )
        .section(
            ConfigSection::new("tracking", "admin.shipping.group_tracking")
                .field(
                    ConfigField::new(
                        SYNC_INTERVAL,
                        "admin.shipping.sync_interval",
                        FieldKind::Number {
                            min: keys::SYNC_RANGE.0,
                            max: keys::SYNC_RANGE.1,
                        },
                    )
                    .default_value("30")
                    .hint("admin.shipping.hint_shipping_sync_interval"),
                )
                .field(
                    ConfigField::bool(COD_AUTO_RECORD, "admin.shipping.cod_auto_record")
                        .hint("admin.shipping.hint_shipping_cod_auto_record"),
                ),
        )
}

/// A carrier running for the store.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CarrierView {
    id: String,
    capabilities: crate::shop_shipping::application::providers::CapabilitySet,
    settings_url: Option<String>,
}

/// The address block of the pick-up address, when a provider serves its country.
async fn origin_block(
    store: &AdminStore,
    country: &str,
    values: &BTreeMap<String, String>,
) -> laravel::Result<serde_json::Value> {
    let context = AddressContext::load(store.store(), current_locale()).await?;
    let set = field_set(&context, Some(country), Context::AdminOrder).await?;
    if !set.has_provider() {
        return Ok(serde_json::Value::Null);
    }
    let codes = values
        .get(ORIGIN_META)
        .map(|raw| crate::shop_shipping::application::settings::codes_from_meta(raw))
        .unwrap_or_default();
    let mut current: BTreeMap<String, String> = ORIGIN_FIELDS
        .iter()
        .map(|(key, field)| ((*field).to_string(), values.get(*key).cloned().unwrap_or_default()))
        .collect();
    current.insert("country".into(), country.to_string());
    for (component, code) in &codes.components {
        if let Some(field) = set
            .fields
            .iter()
            .find(|f| f.component.as_deref() == Some(component.as_str()))
        {
            current.insert(format!("{}_code", field.name), code.clone());
        }
    }
    Ok(serde_json::json!({
        "schema": set.public(),
        "values": current,
        "endpoint": endpoint_base(),
        "locale": context.locale().as_str(),
        "texts": block_texts(&context),
    }))
}

/// `GET config/shipping` — the tab.
///
/// # Errors
///
/// Database, container or translation failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub async fn show(store: AdminStore, auth: Auth<AdminUser>) -> laravel::Result<Page> {
    let labels = translator().await?;
    let tabs = visible_tabs(&auth, &labels).await?;
    let form = view(&form_spec(), &store).await?;
    let settings = StoreSettings::load(store.store()).await?;
    let values: BTreeMap<String, String> = ORIGIN_FIELDS
        .iter()
        .map(|(key, _)| *key)
        .chain([ORIGIN_META])
        .filter_map(|key| settings.get(key).map(|v| (key.to_string(), v)))
        .collect();
    let country = settings.origin().country;
    let carriers: Vec<CarrierView> = bookable(store.store())
        .await?
        .into_iter()
        .map(|(entry, set)| CarrierView {
            settings_url: entry.provider.settings_path().map(admin_url),
            id: entry.id,
            capabilities: set,
        })
        .collect();
    Ok(inertia::render(
        "shop::shipping/Settings",
        props! {
            "form" => form,
            "tabs" => tabs,
            "active" => TAB_KEY,
            "readiness" => readiness_view(store.store(), None, &BTreeMap::new(), false).await?,
            "carriers" => carriers,
            "pluginsUrl" => admin_url(PLUGINS_PATH),
            "originBlock" => origin_block(&store, &country, &values).await?,
            "countries" => shop_countries().await?,
        },
    ))
}

/// Posted values of the tab.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
#[laravel::input]
#[validate(authenticated)]
pub struct SettingsSubmit {
    // WHY: a cleared field arrives blank, which the framework reads as null; `Option` lets it through as "empty".
    #[serde(default)]
    #[validate(max_items(40), each(max_length(4000)))]
    values: BTreeMap<String, Option<String>>,
}

impl SettingsSubmit {
    /// The posted values, a cleared field as an empty string.
    fn into_values(self) -> BTreeMap<String, String> {
        self.values
            .into_iter()
            .map(|(k, v)| (k, v.unwrap_or_default()))
            .collect()
    }
}

/// The pick-up address checked against its country's catalogue: official names and `shipping_origin_meta` from the
/// server (never from the request), or per-field refusals.
async fn normalize_origin(
    store: &AdminStore,
    values: &mut BTreeMap<String, String>,
) -> laravel::Result<Result<(), BTreeMap<String, String>>> {
    // WHY: a post without the pick-up address (API client, partial form) must not wipe the stored codes.
    let submitted =
        ORIGIN_FIELDS.iter().any(|(key, _)| values.contains_key(*key)) || values.contains_key(ORIGIN_COUNTRY);
    values.remove(ORIGIN_META);
    if !submitted {
        return Ok(Ok(()));
    }
    let country = values
        .get(ORIGIN_COUNTRY)
        .map(|c| c.trim().to_ascii_uppercase())
        .unwrap_or_default();
    values.insert(ORIGIN_META.into(), String::new());
    if country.len() != 2 {
        return Ok(Ok(()));
    }
    let context = AddressContext::load(store.store(), current_locale()).await?;
    let mut set = field_set(&context, Some(&country), Context::AdminOrder).await?;
    // WHY: the pick-up address borrows the order form only to match names to codes; which parts a carrier needs is
    // the readiness check's job (S-Cart PHP has no required origin field), so an empty district is not refused.
    for rule in set.rules.values_mut() {
        rule.required = false;
    }
    let mut input: AddressInput = ORIGIN_FIELDS
        .iter()
        .filter_map(|(key, field)| values.get(*key).map(|v| ((*field).to_string(), v.clone())))
        .collect();
    input.insert("country".into(), country);
    for field in ["city", "district", "ward"] {
        if let Some(code) = values.remove(&format!("{field}_code")) {
            input.insert(format!("{field}_code"), code);
        }
    }
    let data: AddressData = AddressData::new();
    match apply_to(&context, &set, &input, data, None).await {
        Ok(applied) => {
            for (key, field) in ORIGIN_FIELDS {
                if let Some(Some(name)) = applied.get(field) {
                    values.insert(key.to_string(), name.clone());
                }
            }
            if let Some(Some(meta)) = applied.get(META_COLUMN) {
                values.insert(ORIGIN_META.into(), meta.clone());
            }
            Ok(Ok(()))
        }
        Err(errors) => Ok(Err(errors
            .into_iter()
            .filter_map(|(field, message)| {
                ORIGIN_FIELDS
                    .iter()
                    .find(|(_, f)| *f == field)
                    .map(|(key, _)| (format!("values.{key}"), message))
            })
            .collect())),
    }
}

/// `POST config/shipping` — saves the tab for the administrator's store.
///
/// # Errors
///
/// Field errors on `values.<key>`; database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub async fn update(store: AdminStore, Valid(submit): Valid<SettingsSubmit>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let mut values = submit.into_values();
    let mut errors = InvalidInput::new();
    for (key, value) in &values {
        if let Some(message) = keys::check(key, value) {
            errors.add(format!("values.{key}"), labels.get(message, &[]));
        }
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    if let Err(refusals) = normalize_origin(&store, &mut values).await? {
        for (key, message) in refusals {
            errors.add(key, message);
        }
        return Err(errors.into());
    }
    if let Some(country) = values.get_mut(ORIGIN_COUNTRY) {
        *country = country.trim().to_ascii_uppercase();
    }
    if let Err(problems) = save(&form_spec(), &store, &values, &[]).await? {
        for problem in problems {
            errors.add(format!("values.{}", problem.key), rule_message(problem.rule, &labels));
        }
        return Err(errors.into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.setting_saved", &[]))?;
    Ok(Redirect::back())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_form_is_well_formed() {
        assert!(form_spec().problems().is_empty(), "{:?}", form_spec().problems());
        assert_eq!(tab().path, "config/shipping");
    }
}
