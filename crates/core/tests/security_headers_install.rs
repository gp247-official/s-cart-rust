//! Feature-Test: a new site and an updated one get the same security header defaults, an update never changes what the
//! owner chose, and the screen's labels exist in every language of the admin area.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-install-lifecycle
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

mod support;

use gp247_core::security_headers::application::settings::DEFAULTS;
use laravel::db;
use laravel::testing::prelude::*;
use support::install::{configured, install, run};

/// Value of a GLOBAL setting.
async fn setting(key: &str) -> Option<String> {
    db::query!("SELECT value FROM gp247_admin_config WHERE store_id = '0' AND key = {key}")
        .scalar::<String>()
        .await
        .expect("read setting")
}

/// Number of GLOBAL rows of the security headers.
async fn setting_rows() -> i64 {
    db::query!("SELECT count(*) FROM gp247_admin_config WHERE store_id = '0' AND code = 'security_headers'")
        .scalar::<i64>()
        .await
        .expect("count settings")
        .unwrap_or_default()
}

#[laravel::test(app = configured)]
async fn a_new_site_starts_with_four_headers_on_and_hsts_off(app: Application) {
    install(&app).await;
    for (key, value) in DEFAULTS {
        assert_eq!(setting(key).await.as_deref(), Some(value), "{key}");
    }
    assert_eq!(setting_rows().await, 8);
}

#[laravel::test(app = configured)]
async fn an_update_adds_missing_defaults_and_keeps_what_the_owner_chose(app: Application) {
    install(&app).await;
    db::query!("UPDATE gp247_admin_config SET value = '0' WHERE store_id = '0' AND key = 'security_header_frame'")
        .update()
        .await
        .expect("owner's choice");
    db::query!("DELETE FROM gp247_admin_config WHERE store_id = '0' AND key = 'security_header_referrer'")
        .update()
        .await
        .expect("older site");
    for _ in 0..2 {
        let updated = run(&app, &["gp247:update"]).await;
        assert_eq!(updated["ok"], true, "{updated}");
    }
    assert_eq!(setting("security_header_frame").await.as_deref(), Some("0"));
    assert_eq!(setting("security_header_referrer").await.as_deref(), Some("1"));
    assert_eq!(setting_rows().await, 8);
}

#[test]
fn every_label_of_the_screen_exists_in_english_vietnamese_and_japanese() {
    let seed: Vec<Vec<String>> =
        serde_json::from_str(include_str!("../resources/seed/languages.json")).expect("seed is JSON");
    let mut keys: Vec<String> = [
        "admin.menu_titles.security_headers",
        "admin.security_headers.title",
        "admin.security_headers.subtitle",
        "admin.security_headers.emergency_off",
        "admin.security_headers.hsts",
        "admin.security_headers.hsts_help",
        "admin.security_headers.hsts_enabled",
        "admin.security_headers.hsts_max_age",
        "admin.security_headers.hsts_subdomains",
        "admin.security_headers.hsts_preload",
        "admin.security_headers.hsts_warning",
        "admin.security_headers.hsts_confirm",
        "admin.security_headers.permissions_granted",
        "admin.security_headers.save",
        "admin.security_headers.saved",
        "admin.security_headers.error_hsts_step",
        "admin.security_headers.error_hsts_preload",
        "admin.security_headers.error_hsts_needs_https",
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    for header in ["frame", "nosniff", "referrer", "permissions"] {
        keys.push(format!("admin.security_headers.{header}"));
        keys.push(format!("admin.security_headers.{header}_help"));
    }
    for seconds in [300, 86_400, 604_800, 2_592_000, 15_552_000, 31_536_000, 63_072_000] {
        keys.push(format!("admin.security_headers.step_{seconds}"));
    }
    for key in &keys {
        for locale in ["en", "vi", "ja"] {
            assert!(
                seed.iter()
                    .any(|row| row.first() == Some(key) && row.get(3).map(String::as_str) == Some(locale)),
                "{key} has no {locale} text"
            );
        }
    }
}
