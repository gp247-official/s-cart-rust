//! The keys of `GoogleCaptcha` (one pair for the whole site, as in S-Cart PHP) and the admin screen that edits them:
//! the site key is public, the secret is stored encrypted and never sent back to the browser.
// @aidlc-unit plugin-manager
// @aidlc-story US-google-captcha-secret-at-rest
// @aidlc-adr ADR-plugin-manager-bundled-google-captcha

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
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::CONFIG_KEY;

/// Admin path of the settings screen.
pub const ADMIN_PATH: &str = "google-captcha/config";
/// Setting: the public site key (S-Cart PHP name).
pub const SITE_KEY: &str = "GoogleCaptcha_site_key";
/// Setting: the secret key, encrypted (S-Cart PHP name, misspelling included, so both editions read the same row).
pub const SECRET_KEY: &str = "GoogleCaptcha_secrect_key";
/// Configuration code of both settings (S-Cart PHP).
const CODE: &str = "GoogleCaptcha_config";
/// Longest key Google issues, with room to spare.
const KEY_MAX: usize = 200;

/// The keys in force.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
#[derive(Clone, PartialEq, Eq)]
pub struct Keys {
    /// Public site key (blank when not set).
    pub site: String,
    /// Secret key, decrypted (blank when not set or unreadable).
    pub secret: String,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // WHY: the secret never reaches a log.
        f.debug_struct("Keys")
            .field("site", &self.site)
            .field("secret_set", &!self.secret.is_empty())
            .finish()
    }
}

/// The keys of the site (GLOBAL rows).
///
/// # Errors
///
/// Configuration failures.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub async fn keys() -> laravel::Result<Keys> {
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let values = repository.values(&StoreId::global()).await?;
    let read = |key: &str| values.get(key).map(|v| v.trim().to_string()).unwrap_or_default();
    Ok(Keys {
        site: read(SITE_KEY),
        secret: read(SECRET_KEY),
    })
}

/// The settings form: both keys on the GLOBAL row.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub fn form_spec() -> ConfigFormSpec {
    ConfigFormSpec::new(CONFIG_KEY, "admin.google_captcha.title", CODE)
        .group(CONFIG_KEY)
        .section(
            ConfigSection::new("keys", "admin.google_captcha.section_keys")
                .hint("admin.google_captcha.section_keys_hint")
                .field(
                    ConfigField::new(
                        SITE_KEY,
                        "admin.google_captcha.site_key",
                        FieldKind::Text { max: KEY_MAX },
                    )
                    .global(),
                )
                .field(ConfigField::new(SECRET_KEY, "admin.google_captcha.secret_key", FieldKind::Secret).global()),
        )
}

/// Menu entry of the screen (shown only where the plugin runs).
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub fn menu_item() -> MenuItem {
    MenuItem::link("shop_setting.google_captcha", "admin.google_captcha.title", ADMIN_PATH)
        .parent("shop_setting")
        .icon("shield-check")
        .order(48)
}

/// Declares the admin path of the screen.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub fn declare_admin(config: &mut Config) {
    if config.section::<CoreConfig>().routes_enabled {
        admin_slots(config).routes([ADMIN_PATH]);
    }
}

/// Mounts the screen behind the admin fence, only while the plugin runs.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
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

/// Submitted values of the form; a secret listed in `clear` is emptied.
#[laravel::input]
#[validate(authenticated)]
pub struct SettingsSubmit {
    // WHY: a cleared field arrives blank, which the framework reads as null; `Option` lets it through as "empty".
    #[serde(default)]
    #[validate(max_items(10), each(max_length(2000)))]
    values: BTreeMap<String, Option<String>>,
    #[serde(default)]
    #[validate(max_items(10))]
    clear: Vec<String>,
}

/// The settings screen; the secret shows only whether it is set.
///
/// # Errors
///
/// Configuration or translation failures.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub async fn show(store: AdminStore) -> laravel::Result<Page> {
    let labels = translator().await?;
    let form = view(&form_spec(), &store).await?;
    let no_tabs: [(); 0] = [];
    Ok(inertia::render(
        "core::config/Form",
        props! {
            "form" => form,
            "tabs" => no_tabs,
            "active" => CONFIG_KEY,
            "secretLabels" => props! {
                "saved" => labels.get("admin.config.secret_saved", &[]),
                "notSet" => labels.get("admin.config.secret_not_set", &[]),
                "clear" => labels.get("admin.config.secret_clear", &[]),
                "clearConfirm" => labels.get("admin.config.secret_clear_confirm", &[]),
                "keep" => labels.get("admin.config.secret_keep_placeholder", &[]),
            },
            "globalHint" => labels.get("admin.config.global_hint", &[]),
        },
    ))
}

/// Saves the keys.
///
/// # Errors
///
/// Field errors on `values.<key>`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub async fn update(store: AdminStore, Valid(submit): Valid<SettingsSubmit>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let values: BTreeMap<String, String> = submit
        .values
        .into_iter()
        .map(|(k, v)| (k, v.unwrap_or_default()))
        .collect();
    if let Err(problems) = save(&form_spec(), &store, &values, &submit.clear).await? {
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
    fn the_form_is_well_made_and_keeps_the_secret_secret() {
        let spec = form_spec();
        assert!(spec.problems().is_empty(), "{:?}", spec.problems());
        let secret = spec.fields().find(|f| f.key == SECRET_KEY).expect("secret field");
        assert!(secret.is_secret());
    }

    #[test]
    fn debug_output_never_shows_the_secret() {
        let keys = Keys {
            site: "site".into(),
            secret: "very-secret".into(),
        };
        assert!(!format!("{keys:?}").contains("very-secret"));
    }
}
