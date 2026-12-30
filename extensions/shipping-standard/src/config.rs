//! Settings of `ShippingStandard`: the fee and the free-shipping threshold per store (store row, else GLOBAL, else
//! 20 / 10000), both in the base currency, and the admin screen that edits them with the shop's readiness checks.
//! Bundled plugins cannot declare an `admin` form in their manifest, so the screen is the crate's own route.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-story US-shop-shipping-readiness-check
// @aidlc-adr ADR-shop-shipping-bundled-standard-provider

use std::collections::BTreeMap;
use std::str::FromStr;

use gp247_core::admin_shell::application::config_form::{save, view};
use gp247_core::admin_shell::application::registry::admin_slots;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigSection, FieldKind};
use gp247_core::admin_shell::domain::registry::MenuItem;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::handlers::config::rule_message;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::infrastructure::middleware::{ExtensionRoute, extension_enabled};
use gp247_shop::shop_shipping::application::settings::readiness_view;
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::inertia::{self, Page, props};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::CONFIG_KEY;

/// Admin path of the settings screen.
pub const ADMIN_PATH: &str = "shipping-standard/config";

/// Setting: fee in the base currency.
pub const FEE: &str = "fee";
/// Setting: cart value (base currency) from which shipping is free.
pub const SHIPPING_FREE: &str = "shipping_free";
/// Default fee.
const DEFAULT_FEE: &str = "20";
/// Default threshold.
const DEFAULT_FREE: &str = "10000";
/// Largest amount accepted on the form.
const MAX_AMOUNT: i64 = 9_999_999_999;

/// The settings in force for a store.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Fee.
    pub fee: Decimal,
    /// Free-shipping threshold (0 = always free).
    pub shipping_free: Decimal,
}

/// A stored amount: a present row holds its number (blank or not a number = 0); an absent row falls through.
fn amount(value: &str) -> Decimal {
    Decimal::from_str(value.trim()).unwrap_or_else(|_| Decimal::from(0))
}

/// Settings of `store` (store row, else GLOBAL row, else the defaults).
///
/// # Errors
///
/// Configuration failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub async fn settings(store: &str) -> laravel::Result<Settings> {
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let store = StoreId::parse(store).unwrap_or_else(|_| StoreId::root());
    let own = repository.values(&store).await?;
    let global = repository.values(&StoreId::global()).await?;
    let read = |key: &str, default: &str| {
        own.get(key)
            .or_else(|| global.get(key))
            .map_or_else(|| amount(default), |v| amount(v))
    };
    Ok(Settings {
        fee: read(FEE, DEFAULT_FEE),
        shipping_free: read(SHIPPING_FREE, DEFAULT_FREE),
    })
}

/// The settings form (fields of the base currency, per store).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub fn form_spec() -> ConfigFormSpec {
    let number = || FieldKind::Number {
        min: 0,
        max: MAX_AMOUNT,
    };
    ConfigFormSpec::new(CONFIG_KEY, "admin.shipping_standard.title", "ShippingStandard_config")
        .group(CONFIG_KEY)
        .section(
            ConfigSection::new("fee", "admin.shipping_standard.section_fee")
                .field(
                    ConfigField::new(FEE, "admin.shipping_standard.fee", number())
                        .hint("admin.shipping_standard.fee_hint"),
                )
                .field(
                    ConfigField::new(SHIPPING_FREE, "admin.shipping_standard.shipping_free", number())
                        .hint("admin.shipping_standard.shipping_free_hint"),
                ),
        )
}

/// Menu entry of the screen (shown only where the plugin runs).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub fn menu_item() -> MenuItem {
    MenuItem::link(
        "shop_setting.shipping_standard",
        "admin.shipping_standard.title",
        ADMIN_PATH,
    )
    .parent("shop_setting")
    .icon("truck")
    .order(45)
}

/// Declares the admin path of the screen.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub fn declare_admin(config: &mut Config) {
    if config.section::<CoreConfig>().routes_enabled {
        admin_slots(config).routes([ADMIN_PATH]);
    }
}

/// Mounts the screen behind the admin fence, only where the plugin runs.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub fn mount_admin(app: &mut Registrar) {
    let enabled = app.config().section::<CoreConfig>().routes_enabled;
    gp247_core::admin_shell::infrastructure::routes::mount_admin(
        app,
        enabled,
        |_| {},
        |route| {
            let path = format!("/{ADMIN_PATH}");
            route
                .get(&path, show)
                .middleware(extension_enabled(ExtensionRoute::plugin(CONFIG_KEY)));
            route
                .post(&path, update)
                .middleware(extension_enabled(ExtensionRoute::plugin(CONFIG_KEY)));
        },
    );
}

/// Submitted values of the form.
#[laravel::input]
#[validate(authenticated)]
pub struct SettingsSubmit {
    // WHY: a cleared field arrives blank, which the framework reads as null; `Option` lets it through as "empty".
    #[serde(default)]
    #[validate(max_items(10), each(max_length(64)))]
    values: BTreeMap<String, Option<String>>,
}

/// The settings screen of the administrator's store, with the checks that keep this carrier out of checkout.
///
/// # Errors
///
/// Configuration or translation failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
pub async fn show(store: AdminStore) -> laravel::Result<Page> {
    let form = view(&form_spec(), &store).await?;
    let readiness = readiness_view(store.store(), Some(CONFIG_KEY), &BTreeMap::new(), true).await?;
    Ok(inertia::render(
        "shop::shipping/ProviderSettings",
        props! {
            "form" => form,
            "readiness" => readiness,
        },
    ))
}

/// Saves the settings for the administrator's store.
///
/// # Errors
///
/// Field errors on `values.<key>`; database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub async fn update(store: AdminStore, Valid(submit): Valid<SettingsSubmit>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let values: BTreeMap<String, String> = submit
        .values
        .into_iter()
        .map(|(k, v)| (k, v.unwrap_or_default()))
        .collect();
    if let Err(problems) = save(&form_spec(), &store, &values, &[]).await? {
        let mut errors = InvalidInput::new();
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
    fn stored_amounts_read_as_php_does() {
        assert_eq!(amount(" 12.5 "), Decimal::from_str("12.5").unwrap());
        assert_eq!(amount(""), Decimal::from(0));
        assert_eq!(amount("1,5"), Decimal::from(0));
        assert!(form_spec().problems().is_empty(), "{:?}", form_spec().problems());
    }
}
