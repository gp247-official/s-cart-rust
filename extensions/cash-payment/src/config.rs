//! The note of `CashPayment` per store (the store's own, else the shared one, else the default — S-Cart PHP
//! `AppConfig::resolveSetting`) and the admin screen that edits it with the payment readiness checks.
// @aidlc-unit storefront
// @aidlc-story US-cash-payment-per-store-config
// @aidlc-story US-cash-payment-config-readiness
// @aidlc-adr ADR-storefront-checkout-payment-methods

use std::collections::BTreeMap;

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
use gp247_shop::payment_request::application::settings::readiness_view;
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::CONFIG_KEY;

/// Admin path of the settings screen.
pub const ADMIN_PATH: &str = "cash-payment/config";

/// Setting: what the shopper reads beside the method.
pub const NOTE: &str = "note";
/// Note of a site that never saved one.
pub const DEFAULT_NOTE: &str = "Pay in cash when the goods are delivered.";
/// Longest note.
const NOTE_MAX: usize = 500;

/// The note of `store`: its own, else the shared one, else [`DEFAULT_NOTE`]; a note saved blank stays blank.
///
/// # Errors
///
/// Configuration failures.
///
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
pub async fn note(store: &str) -> laravel::Result<String> {
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let store = StoreId::parse(store).unwrap_or_else(|_| StoreId::root());
    if let Some(own) = repository.values(&store).await?.get(NOTE) {
        return Ok(own.trim().to_string());
    }
    let shared = repository.values(&StoreId::global()).await?;
    Ok(shared
        .get(NOTE)
        .map_or(DEFAULT_NOTE, |shared| shared.trim())
        .to_string())
}

/// The settings form: the root store edits the shared note, another store its own.
///
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
pub fn form_spec() -> ConfigFormSpec {
    ConfigFormSpec::new(CONFIG_KEY, "admin.cash_payment.title", "CashPayment_config")
        .group(CONFIG_KEY)
        .section(
            ConfigSection::new("note", "admin.cash_payment.section_note").field(
                ConfigField::new(NOTE, "admin.cash_payment.note", FieldKind::Textarea { max: NOTE_MAX })
                    .hint("admin.cash_payment.note_hint")
                    .default_value(DEFAULT_NOTE)
                    .layered(),
            ),
        )
}

/// Menu entry of the screen (shown only where the plugin runs).
///
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
pub fn menu_item() -> MenuItem {
    MenuItem::link("shop_setting.cash_payment", "admin.cash_payment.title", ADMIN_PATH)
        .parent("shop_setting")
        .icon("banknote")
        .order(46)
}

/// Declares the admin path of the screen.
///
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
pub fn declare_admin(config: &mut Config) {
    if config.section::<CoreConfig>().routes_enabled {
        admin_slots(config).routes([ADMIN_PATH]);
    }
}

/// Mounts the screen behind the admin fence, only where the plugin runs.
///
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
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
    #[validate(max_items(10), each(max_length(2000)))]
    values: BTreeMap<String, Option<String>>,
}

/// The settings screen of the administrator's store, with the checks that keep this method out of checkout.
///
/// # Errors
///
/// Configuration or translation failures.
///
/// AI-DLC: unit storefront · story US-cash-payment-config-readiness
pub async fn show(store: AdminStore) -> laravel::Result<Page> {
    let form = view(&form_spec(), &store).await?;
    let readiness = readiness_view(store.store(), Some(CONFIG_KEY)).await?;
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
/// AI-DLC: unit storefront · story US-cash-payment-per-store-config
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
    fn the_form_is_well_made() {
        assert!(form_spec().problems().is_empty(), "{:?}", form_spec().problems());
    }
}
