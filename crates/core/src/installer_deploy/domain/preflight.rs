//! What must hold before a site is installed, judged from the configuration.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-single-binary-install
// @aidlc-story US-DEP-security-production-config
// @aidlc-adr ADR-installer-deploy-generated-environment-secrets

use crate::system_cli::domain::health::{HealthLevel, HealthReport};

/// State of a secret key; its value never travels further than this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    /// Not set.
    Missing,
    /// Set, but not a key the encrypter accepts.
    Invalid,
    /// Usable.
    Valid,
}

/// `APP_KEY`: without it every page fails, although the server starts.
///
/// AI-DLC: unit installer-deploy · story US-DEP-security-production-config
pub fn app_key(state: KeyState) -> HealthReport {
    match state {
        KeyState::Valid => HealthReport::new(HealthLevel::Ok, "APP_KEY is set"),
        KeyState::Missing => HealthReport::new(
            HealthLevel::Critical,
            "APP_KEY is not set, so every page fails; create the settings file with `gp247:env-init` or a key with `key:generate --show`",
        ),
        KeyState::Invalid => HealthReport::new(
            HealthLevel::Critical,
            "APP_KEY is not a valid key; create one with `key:generate --show`",
        ),
    }
}

/// `GP247_SECRET_KEY`: without it passwords and tokens in the settings can neither be saved nor read.
///
/// AI-DLC: unit installer-deploy · story US-DEP-security-production-config
pub fn secret_key(usable: bool) -> HealthReport {
    if usable {
        HealthReport::new(HealthLevel::Ok, "GP247_SECRET_KEY is set")
    } else {
        HealthReport::new(
            HealthLevel::Critical,
            "GP247_SECRET_KEY is missing or invalid, so secrets in the settings cannot be saved; create one with `gp247:secret-key`",
        )
    }
}

/// `APP_URL`: its host is the root store's domain; production sites need HTTPS for secure cookies.
///
/// AI-DLC: unit installer-deploy · story US-DEP-security-production-config
pub fn app_url(url: &str, has_host: bool, production: bool) -> HealthReport {
    let https = url.trim().to_ascii_lowercase().starts_with("https://");
    if !has_host {
        HealthReport::new(
            HealthLevel::Critical,
            "APP_URL is not an address such as https://shop.example.com",
        )
    } else if production && !https {
        HealthReport::new(
            HealthLevel::Warning,
            "APP_URL does not start with https://, so sign-in cookies are not protected; serve the site over HTTPS",
        )
    } else {
        HealthReport::new(HealthLevel::Ok, "APP_URL is set")
    }
}

/// `APP_ENV`: names are case-sensitive, so `Production` silently is not production.
///
/// AI-DLC: unit installer-deploy · story US-DEP-security-production-config
pub fn app_env(name: &str) -> HealthReport {
    const KNOWN: [&str; 4] = ["local", "testing", "staging", "production"];
    if KNOWN.contains(&name) {
        HealthReport::new(HealthLevel::Ok, format!("APP_ENV is {name}"))
    } else {
        HealthReport::new(
            HealthLevel::Warning,
            format!("APP_ENV is `{name}`, which is not production; write `production` in lower case on a live site"),
        )
    }
}

/// Whether the cache store `driver` answers; every page and process needs it. `answers` is `None` for a store that is
/// not a server of its own.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-docker-compose-stack
pub fn cache_connection(driver: &str, answers: Option<bool>) -> HealthReport {
    match answers {
        Some(true) => HealthReport::new(HealthLevel::Ok, format!("{driver} store answers")),
        Some(false) => HealthReport::new(
            HealthLevel::Critical,
            format!("the {driver} cache store does not answer, so pages fail; start it or correct its address"),
        ),
        None => HealthReport::new(HealthLevel::Ok, format!("the {driver} store is not a separate service")),
    }
}

/// Whether the Redis that keeps page content answers; `None` when the site keeps it with the other cached values. Without
/// it pages are read from the database, so nothing stops.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
pub fn content_cache(answers: Option<bool>) -> HealthReport {
    match answers {
        Some(true) => HealthReport::new(HealthLevel::Ok, "page content is kept in Redis, which answers"),
        Some(false) => HealthReport::new(
            HealthLevel::Warning,
            "Redis does not answer, so pages are slower; everything still works. Start it or correct REDIS_URL",
        ),
        None => HealthReport::new(HealthLevel::Ok, "page content is kept in the default cache store"),
    }
}

/// Whether installing must stop: a critical finding always, except the cache store of a site that is not in
/// production, which only warns.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-single-binary-install
pub fn blocks_install(name: &str, level: HealthLevel, production: bool) -> bool {
    level == HealthLevel::Critical && (production || name != "cache_store")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_are_critical_and_say_how_to_make_one() {
        assert_eq!(app_key(KeyState::Valid).level, HealthLevel::Ok);
        for state in [KeyState::Missing, KeyState::Invalid] {
            assert_eq!(app_key(state).level, HealthLevel::Critical);
            assert!(app_key(state).detail.contains("key:generate"));
        }
        assert_eq!(secret_key(true).level, HealthLevel::Ok);
        assert!(secret_key(false).detail.contains("gp247:secret-key"));
    }

    #[test]
    fn a_production_address_should_be_https() {
        assert_eq!(app_url("https://a.test", true, true).level, HealthLevel::Ok);
        assert_eq!(app_url("http://a.test", true, true).level, HealthLevel::Warning);
        assert_eq!(app_url("http://localhost", true, false).level, HealthLevel::Ok);
        assert_eq!(app_url("", false, false).level, HealthLevel::Critical);
    }

    #[test]
    fn a_misspelled_environment_is_flagged() {
        assert_eq!(app_env("production").level, HealthLevel::Ok);
        assert_eq!(app_env("Production").level, HealthLevel::Warning);
    }

    #[test]
    fn a_cache_that_is_down_stops_an_install_everywhere() {
        assert_eq!(cache_connection("redis", Some(true)).level, HealthLevel::Ok);
        assert_eq!(cache_connection("database", None).level, HealthLevel::Ok);
        let down = cache_connection("redis", Some(false));
        assert!(down.detail.contains("redis"));
        assert!(blocks_install("cache_connection", down.level, false));
    }

    #[test]
    fn a_stopped_redis_warns_and_never_stops_an_install() {
        assert_eq!(content_cache(None).level, HealthLevel::Ok);
        assert_eq!(content_cache(Some(true)).level, HealthLevel::Ok);
        let down = content_cache(Some(false));
        assert!(down.detail.contains("REDIS_URL"));
        assert_eq!(down.level, HealthLevel::Warning);
        assert!(!blocks_install("content_cache", down.level, true));
    }

    #[test]
    fn a_private_cache_only_stops_a_production_install() {
        assert!(blocks_install("cache_store", HealthLevel::Critical, true));
        assert!(!blocks_install("cache_store", HealthLevel::Critical, false));
        assert!(blocks_install("app_key", HealthLevel::Critical, false));
        assert!(!blocks_install("app_key", HealthLevel::Warning, true));
    }
}
