//! Feature-Test: the emergency switch in the environment stops every security header the application sends, whatever
//! the saved settings say, and the screen says so.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-emergency-off
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

mod support;

use gp247_core::testing::assert_test_database;
use laravel::testing::prelude::*;
use support::security_headers::{JSON, PAGE, SCREEN, administrator, emergency_off, headers, store, values};

const ALL: [&str; 5] = [
    "x-frame-options",
    "x-content-type-options",
    "referrer-policy",
    "permissions-policy",
    "strict-transport-security",
];

#[laravel::test(app = emergency_off)]
async fn with_the_emergency_switch_the_application_sends_no_security_header(app: Application) {
    assert_test_database().await;
    store(headers(true, true, true, true)).await;
    for path in [PAGE, JSON, "/__sh/nothing-here"] {
        let response = app.get(path).await;
        for name in ALL {
            assert!(values(&response, name).is_empty(), "{path} still sends {name}");
        }
    }
}

#[laravel::test(app = emergency_off)]
async fn the_screen_tells_the_administrator_the_switch_is_set(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    let admin = administrator("owner").await;
    let page = app.get(SCREEN).acting_as(&admin).await;
    page.assert_ok().assert_inertia().equals("emergency_off", true);
}
