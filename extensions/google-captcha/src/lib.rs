//! Google reCAPTCHA for S-Cart (bundled plugin `GoogleCaptcha`): the v2 checkbox on the forms a store guards
//! (register, forgotten password, order confirmation…), chosen in the shop settings' captcha tab. One pair of keys
//! for the whole site, the secret stored encrypted. Turned on and off from the admin Extensions screen.
// @aidlc-unit plugin-manager
// @aidlc-story US-google-captcha-secret-at-rest
// @aidlc-adr ADR-plugin-manager-bundled-google-captcha
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle

pub mod config;
pub mod install;
pub mod recaptcha;
pub mod seed;

use std::sync::Arc;
use std::time::Duration;

use gp247_core::plugin_manager::application::bundled::{BundledPlugin, declare_bundled};
use gp247_core::plugin_manager::application::capabilities::{
    CaptchaCapability, ProviderOwner, RegisteredProvider, register_provider,
};
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use recaptcha::{DEFAULT_TIMEOUT_MS, RecaptchaV2};

/// Extension key (`configKey` of the manifest), also the captcha method stored in the shop settings.
pub const CONFIG_KEY: &str = "GoogleCaptcha";

/// Release number of this plugin.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The manifest of the plugin (`gp247.json`), compiled in.
pub const MANIFEST: &str = include_str!("../gp247.json");

/// The registration of the captcha, owned by the `GoogleCaptcha` extension so it is offered only while it runs.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub fn registered_provider(timeout: Duration) -> RegisteredProvider<CaptchaCapability> {
    RegisteredProvider {
        id: CONFIG_KEY.to_string(),
        owner: ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: CONFIG_KEY.to_string(),
        },
        spec_version: 1,
        order: 0,
        provider: Arc::new(RecaptchaV2::new(timeout)),
    }
}

/// Entry point that wires the plugin into an application.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub struct GoogleCaptchaServiceProvider;

impl ServiceProvider for GoogleCaptchaServiceProvider {
    /// Declares the plugin to the extension manager (off until an administrator turns it on), its settings screen,
    /// its texts command and its captcha provider.
    fn config(&self, config: &mut Config, env: &Env) {
        declare_bundled(config, BundledPlugin::from_manifest(MANIFEST).menu(config::menu_item()));
        config::declare_admin(config);
        install::declare(config);
        let timeout = env
            .get::<u64>("GOOGLE_CAPTCHA_TIMEOUT_MS")
            .filter(|millis| *millis > 0)
            .unwrap_or(DEFAULT_TIMEOUT_MS);
        if let Err(error) = register_provider(config, registered_provider(Duration::from_millis(timeout))) {
            // WHY: a refused provider only removes this method from the captcha choices; the application still starts.
            tracing::error!(%error, "GoogleCaptcha provider not registered");
        }
    }

    /// Mounts the settings screen and registers the texts command.
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        config::mount_admin(app);
    }
}
