//! Feature-Test: HSTS only goes out when the owner switched it on and the visitor came over HTTPS, and its settings
//! cannot be saved in a way that locks a site out.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-hsts-opt-in
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

mod support;

use gp247_core::security_headers::InvalidSecuritySetting;
use gp247_core::security_headers::application::settings::{SettingsInput, save};
use gp247_core::testing::assert_test_database;
use laravel::testing::prelude::*;
use support::security_headers::{PROXY, behind_proxy, create, headers, store, values};

const HSTS: &str = "strict-transport-security";
/// The page asked over plain HTTP: whether the visitor used HTTPS then only comes from a trusted proxy.
const PLAIN_PAGE: &str = "http://localhost/__sh/page";

/// Settings with HSTS on for one year, every subdomain included.
fn one_year() -> SettingsInput {
    SettingsInput {
        hsts_enabled: true,
        hsts_max_age: 31_536_000,
        hsts_subdomains: true,
        ..headers(true, true, true, true)
    }
}

#[laravel::test(app = behind_proxy)]
async fn a_visitor_over_https_gets_hsts_with_the_chosen_period(app: Application) {
    assert_test_database().await;
    store(one_year()).await;
    let page = app
        .get(PLAIN_PAGE)
        .with_ip(PROXY)
        .header("x-forwarded-proto", "https")
        .await;
    page.assert_ok();
    assert_eq!(values(&page, HSTS), ["max-age=31536000; includeSubDomains"]);
}

#[laravel::test(app = behind_proxy)]
async fn a_visitor_over_plain_http_never_gets_hsts(app: Application) {
    assert_test_database().await;
    store(one_year()).await;
    let plain = app.get(PLAIN_PAGE).await;
    assert!(values(&plain, HSTS).is_empty());
    let forged = app
        .get(PLAIN_PAGE)
        .with_ip([203, 0, 113, 9])
        .header("x-forwarded-proto", "https")
        .await;
    assert!(
        values(&forged, HSTS).is_empty(),
        "only a trusted proxy may say the visitor used HTTPS"
    );
}

#[laravel::test(app = behind_proxy)]
async fn a_new_site_sends_no_hsts_even_over_https(app: Application) {
    assert_test_database().await;
    let page = app
        .get(PLAIN_PAGE)
        .with_ip(PROXY)
        .header("x-forwarded-proto", "https")
        .await;
    assert!(values(&page, HSTS).is_empty());
}

#[laravel::test(app = create)]
async fn hsts_cannot_be_switched_on_while_the_site_address_is_not_https(app: Application) {
    assert_test_database().await;
    assert_eq!(
        save(&one_year()).await.expect("no database error"),
        Err(InvalidSecuritySetting::HstsNeedsHttps)
    );
    let page = app.get(PLAIN_PAGE).await;
    assert!(values(&page, HSTS).is_empty());
}

#[laravel::test(app = behind_proxy)]
async fn preload_is_refused_without_every_subdomain_or_a_full_year(app: Application) {
    assert_test_database().await;
    for input in [
        SettingsInput {
            hsts_preload: true,
            hsts_subdomains: false,
            ..one_year()
        },
        SettingsInput {
            hsts_preload: true,
            hsts_max_age: 15_552_000,
            ..one_year()
        },
    ] {
        assert_eq!(
            save(&input).await.expect("no database error"),
            Err(InvalidSecuritySetting::PreloadNeedsSubdomainsAndYear)
        );
    }
    assert_eq!(
        save(&SettingsInput {
            hsts_max_age: 1_000,
            ..one_year()
        })
        .await
        .expect("no database error"),
        Err(InvalidSecuritySetting::UnknownStep)
    );
    store(SettingsInput {
        hsts_preload: true,
        hsts_max_age: 63_072_000,
        ..one_year()
    })
    .await;
    let page = app
        .get(PLAIN_PAGE)
        .with_ip(PROXY)
        .header("x-forwarded-proto", "https")
        .await;
    assert_eq!(values(&page, HSTS), ["max-age=63072000; includeSubDomains; preload"]);
}
