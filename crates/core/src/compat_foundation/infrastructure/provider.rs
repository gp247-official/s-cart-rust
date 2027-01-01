//! Service provider and configuration section of `gp247-core`.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-developer-route-override
// @aidlc-story US-compat-foundation-framework-adapter-layer
// @aidlc-adr ADR-compat-foundation-package-route-config

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use laravel::config::filesystems::LocalDisk;
use laravel::config::mail::MailerConfig;
use laravel::config::{Config, Env, Section};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use super::address_limit::limit_address;
use super::api;
use super::runtime_config;
use super::session_store;
use super::smtp_transport::SmtpTransport;
use super::store_context::{store_context, trusted_proxy_list};
use super::translations::{self, CoreTranslations, TRANSLATIONS_TICK, refresh_translation_memo, refresh_translations};
use crate::admin_shell::application::media_library::MEDIA_DISK;
use crate::admin_shell::domain::media_path::MEDIA_ROOT;
use crate::admin_shell::infrastructure as admin_shell;
use crate::api_sync;
use crate::compat_foundation::application::store_state::StoreStates;
use crate::compat_foundation::application::{content_cache, outbound, session_upkeep};
use crate::installer_deploy::infrastructure as installer_deploy;
use crate::plugin_manager;
use crate::rbac::infrastructure as rbac;
use crate::security_headers;
use crate::system_cli::application::health_checks::health_checks;
use crate::system_cli::application::precondition::{DATABASE_TIMEOUT, InstallProbe};
use crate::system_cli::infrastructure as system_cli;

laravel::db::migrations!(fn migrations = "database/migrations");

/// Shortest interval between two translation refresh ticks (ticks may not run with a zero interval).
const MIN_TICK_INTERVAL: Duration = Duration::from_secs(1);

/// Configuration of `gp247-core`, read from the application's environment.
///
/// Every GP247 crate exposes a route prefix and an on/off switch so an application can move or replace
/// the crate's screens without a duplicate-route boot error (ADR-compat-foundation-package-route-config).
///
/// AI-DLC: unit compat-foundation · story US-CMP-developer-route-override
#[derive(Clone, Section)]
pub struct CoreConfig {
    /// URL prefix of the admin area (PHP: `GP247_ADMIN_PREFIX`).
    #[env("GP247_ADMIN_PREFIX", default = "gp247_admin")]
    pub admin_prefix: String,
    /// Whether the core registers its routes at all.
    #[env("GP247_CORE_ROUTES", default = true)]
    pub routes_enabled: bool,
    /// Reverse proxies (IPs or CIDRs, comma separated) whose `X-Forwarded-*` headers are trusted.
    /// Empty: no proxy is trusted and forwarded headers are ignored; `*` and catch-all ranges are refused
    /// (ADR-compat-foundation-store-resolution-by-host).
    #[env("GP247_TRUSTED_PROXIES", default = "")]
    pub trusted_proxies: String,
    /// Key encrypting configuration secrets (`base64:...`, AES-256-GCM); separate from `APP_KEY`.
    #[env("GP247_SECRET_KEY")]
    pub secret_key: Option<String>,
    /// Previous secret key: still decrypts while `gp247:secret-rotate` moves secrets to the current key.
    #[env("GP247_SECRET_PREVIOUS_KEY")]
    pub secret_previous_key: Option<String>,
    /// Where copies of page content are kept: `redis`, or empty for the default cache store
    /// (ADR-installer-deploy-redis-optional-at-runtime).
    #[env("GP247_CONTENT_CACHE", default = "")]
    pub content_cache: String,
    /// New visitor sessions one address (an IPv6 `/64` network) may start per minute in each web process; `0` for no
    /// limit. Past it pages are answered without keeping a session (ADR-compat-foundation-visitor-session-limit).
    #[env("GP247_SESSIONS_PER_MINUTE", default = 120)]
    pub sessions_per_minute: u32,
    /// Longest time, in milliseconds, a process keeps serving configuration another process changed.
    #[env("GP247_CONFIG_CHECK_INTERVAL_MS", default = 1000)]
    pub config_check_interval_ms: u64,
    /// Seconds before an unreadable configuration secret is reported again (across every process).
    #[env("GP247_DECRYPT_REPORT_TTL", default = 3600)]
    pub decrypt_report_ttl_secs: u64,
    /// Login attempts per account and IP, `"<max>,<minutes>"`, shared by every sign-in channel of an audience.
    #[env("GP247_LOGIN_THROTTLE", default = "5,1")]
    pub login_throttle: String,
    /// Login attempts per IP across accounts, `"<max>,<minutes>"`.
    #[env("GP247_LOGIN_IP_THROTTLE", default = "20,1")]
    pub login_ip_throttle: String,
    /// Login attempts per account from every address, `"<max>,<minutes>"` (against guessing from rotating
    /// addresses).
    #[env("GP247_LOGIN_ACCOUNT_THROTTLE", default = "30,15")]
    pub login_account_throttle: String,
    /// Whether the application sends security headers; `false` (`GP247_SECURITY_HEADERS=0`) is the emergency switch that
    /// overrides the saved settings (ADR-security-headers-settings-hsts-kill-switch).
    #[env("GP247_SECURITY_HEADERS", default = true)]
    pub security_headers: bool,
    /// Whether a store other than the root one may send over an SMTP server on this machine or a private network
    /// (`GP247_SMTP_SUBSTORE_PRIVATE_NETWORK=true`) — never a link-local or cloud metadata address: the site owner's
    /// choice, never an admin setting (ADR-compat-foundation-substore-smtp-network-guard).
    #[env("GP247_SMTP_SUBSTORE_PRIVATE_NETWORK", default = false)]
    pub smtp_substore_private_network: bool,
    /// Whether what administrators change is recorded in the operation log (`GP247_ADMIN_LOG`).
    #[env("GP247_ADMIN_LOG", default = true)]
    pub admin_log: bool,
    /// More parts of field names the operation log masks, comma separated, on top of the built-in ones.
    #[env("GP247_ADMIN_LOG_EXCEPT", default = "")]
    pub admin_log_except: String,
    /// Days the operation log is kept; never fewer than 90.
    #[env("GP247_ADMIN_LOG_KEEP_DAYS", default = "365")]
    pub admin_log_keep_days: String,
    /// Days failed sign-ins are kept.
    #[env("GP247_LOGIN_FAILURE_KEEP_DAYS", default = "30")]
    pub login_failure_keep_days: String,
    /// Days a notice is kept after an administrator read it.
    #[env("GP247_NOTICE_READ_KEEP_DAYS", default = "90")]
    pub notice_read_keep_days: String,
    /// Days a notice is kept at most.
    #[env("GP247_NOTICE_KEEP_DAYS", default = "365")]
    pub notice_keep_days: String,
}

impl fmt::Debug for CoreConfig {
    /// Lists the settings with both secret keys redacted.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redact = |key: &Option<String>| key.as_ref().map(|_| "<redacted>");
        f.debug_struct("CoreConfig")
            .field("admin_prefix", &self.admin_prefix)
            .field("routes_enabled", &self.routes_enabled)
            .field("trusted_proxies", &self.trusted_proxies)
            .field("secret_key", &redact(&self.secret_key))
            .field("secret_previous_key", &redact(&self.secret_previous_key))
            .field("content_cache", &self.content_cache)
            .field("sessions_per_minute", &self.sessions_per_minute)
            .field("config_check_interval_ms", &self.config_check_interval_ms)
            .field("decrypt_report_ttl_secs", &self.decrypt_report_ttl_secs)
            .field("login_throttle", &self.login_throttle)
            .field("login_ip_throttle", &self.login_ip_throttle)
            .field("login_account_throttle", &self.login_account_throttle)
            .field("security_headers", &self.security_headers)
            .field("smtp_substore_private_network", &self.smtp_substore_private_network)
            .field("admin_log", &self.admin_log)
            .field("admin_log_except", &self.admin_log_except)
            .field("admin_log_keep_days", &self.admin_log_keep_days)
            .field("login_failure_keep_days", &self.login_failure_keep_days)
            .field("notice_read_keep_days", &self.notice_read_keep_days)
            .field("notice_keep_days", &self.notice_keep_days)
            .finish()
    }
}

/// Entry point that wires `gp247-core` into an application.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-framework-adapter-layer
pub struct CoreServiceProvider;

impl ServiceProvider for CoreServiceProvider {
    /// Registers the configuration sections declared in this crate.
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        content_cache::configure(&mut config.cache);
        admin_shell::provider::configure(config);
        rbac::provider::configure(config);
        system_cli::provider::configure(config);
        installer_deploy::provider::configure(config);
        plugin_manager::infrastructure::provider::configure(config);
        security_headers::infrastructure::provider::configure(config);
        api::provider::configure(config);
        api_sync::infrastructure::provider::configure(config);
        health_checks(config).add(Arc::new(session_upkeep::SessionTableCheck));
        // WHY: the framework has no SMTP transport; every store's SMTP mail goes through this one custom mailer, which
        // reads the store's account when it sends (ADR-compat-foundation-smtp-transport).
        config
            .mail
            .add_mailer(outbound::SMTP_MAILER, MailerConfig::custom(outbound::SMTP_MAILER));
        // WHY no mount: the web server already serves `public/`, with the validators browsers need to keep pictures; the
        // disk only writes (ADR-admin-shell-media-manager).
        config
            .filesystems
            .add_disk(MEDIA_DISK, LocalDisk::new(format!("public{MEDIA_ROOT}")));
    }

    /// Registers services, migrations and routes of the core.
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        session_store::register(app);
        session_upkeep::schedule(app);
        app.discover(env!("CARGO_CRATE_NAME"));
        admin_shell::provider::register(app);
        rbac::provider::register(app);
        system_cli::provider::register(app);
        installer_deploy::provider::register(app);
        plugin_manager::infrastructure::provider::register(app);
        api::provider::register(app);
        api_sync::infrastructure::provider::register(app);
        let config = app.config().section::<CoreConfig>().clone();
        let middleware = app.middleware();
        // WHY: hosts are checked against the store table by `store_context`; the framework's APP_URL-only check
        // would refuse every additional store domain.
        middleware.trust_hosts(["*"]);
        match trusted_proxy_list(&config.trusted_proxies) {
            Ok(proxies) if proxies.is_empty() => {}
            Ok(proxies) => {
                if let Err(error) = middleware.try_trust_proxies(&proxies) {
                    tracing::error!(%error, "GP247_TRUSTED_PROXIES is invalid; trusting no proxy");
                }
            }
            Err(entry) => tracing::error!(
                entry,
                "GP247_TRUSTED_PROXIES must list the reverse proxies themselves, not every address; trusting no proxy"
            ),
        }
        middleware.prepend(store_context);
        // WHY after `store_context`: the one prepended last runs first, and a refusal needs no store.
        middleware.prepend(limit_address);
        middleware.append(refresh_translations);
        // WHY last: the security headers must run outside every other global middleware of the core.
        security_headers::infrastructure::provider::register(app);
        app.singleton(async |app| Ok(runtime_config::repository(app.config().section::<CoreConfig>())));
        app.mail()
            .extend(outbound::SMTP_MAILER, async |_app, _mailer| Ok(SmtpTransport));
        app.singleton(async |app| Ok(super::store_context::store_hosts(app.config().section::<CoreConfig>())));
        app.singleton(async |app| {
            Ok(StoreStates::new(
                app.config().section::<CoreConfig>().config_check_interval_ms,
            ))
        });
        // WHY: the `t()` template function is synchronous, so it holds the same store the middleware refreshes.
        let store = Arc::new(translations::translations(&config));
        app.instance_as(store.clone());
        app.views()
            .minijinja(move |environment| translations::add_template_functions(environment, store.clone()));
        // WHY: workers and long-running commands render mail and labels outside any request, so the memo is
        // refreshed on a tick there; short-lived commands are covered by the load in `boot`.
        let interval = Duration::from_millis(config.config_check_interval_ms).max(MIN_TICK_INTERVAL);
        app.ticks()
            .every(interval, refresh_translation_memo)
            .name(TRANSLATIONS_TICK);
        admin_shell::routes::mount(app, config.routes_enabled);
    }

    /// Loads translations once at start, so labels render in every process, not only after a first request.
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        admin_shell::provider::boot(app).await?;
        system_cli::provider::boot(app).await?;
        installer_deploy::provider::boot(app).await?;
        plugin_manager::infrastructure::provider::boot(app).await?;
        // WHY ask first: on a database without tables, or one that does not answer, there is nothing to load, and trying would
        // greet the owner of a new site with database errors at every command up to and including `gp247:install`.
        match laravel::task::timeout(DATABASE_TIMEOUT, InstallProbe::installed()).await {
            Ok(Ok(true)) => {
                let store = app.resolve::<CoreTranslations>().await?;
                if let Err(error) = store.refresh().await {
                    tracing::warn!(%error, "translations not loaded at start; labels show their keys until they load");
                }
            }
            Ok(Ok(false)) => {}
            // WHY only a warning: commands such as the doctor must run while the database is down.
            _ => tracing::warn!("the database does not answer; labels show their keys until it does"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_never_shows_the_secret_keys() {
        let config = CoreConfig {
            admin_prefix: "gp247_admin".into(),
            routes_enabled: true,
            trusted_proxies: String::new(),
            secret_key: Some("base64:current-secret".into()),
            secret_previous_key: Some("base64:previous-secret".into()),
            content_cache: String::new(),
            sessions_per_minute: 120,
            config_check_interval_ms: 1000,
            decrypt_report_ttl_secs: 3600,
            login_throttle: "5,1".into(),
            login_ip_throttle: "20,1".into(),
            login_account_throttle: "30,15".into(),
            security_headers: true,
            smtp_substore_private_network: false,
            admin_log: true,
            admin_log_except: String::new(),
            admin_log_keep_days: "365".into(),
            login_failure_keep_days: "30".into(),
            notice_read_keep_days: "90".into(),
            notice_keep_days: "365".into(),
        };
        let shown = format!("{config:?}");
        assert!(
            !shown.contains("current-secret") && !shown.contains("previous-secret"),
            "{shown}"
        );
        assert!(shown.contains("<redacted>") && shown.contains("gp247_admin"), "{shown}");
        let unset = CoreConfig {
            secret_key: None,
            ..config
        };
        assert!(format!("{unset:?}").contains("secret_key: None"));
    }
}
