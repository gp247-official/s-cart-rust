//! Feature-Test (app level, every bundled plugin installed): no storefront route escapes the maintenance mode, and
//! what must keep working while the store is closed — webhooks of payment and shipping services, payment links — does.
// @aidlc-unit storefront
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-storefront-maintenance-mode

use std::any::type_name_of_val;

use gp247_core::admin_shell::AdminStore;
use gp247_core::admin_shell::application::store_info::set_active;
use gp247_core::testing::assert_test_database;
use gp247_front::storefront::application::visitor::recognize_visitor;
use laravel::db;
use laravel::testing::prelude::*;

/// First segments of routes that are not storefront pages.
const OTHER_AREAS: [&str; 9] = [
    "/gp247_admin",
    "/api",
    "/theme-assets",
    "/plugin-assets",
    "/vendor",
    "/up",
    "/ext/",
    "/broadcasting/",
    "/_workflow/",
];
/// Storefront addresses that stay open while the store is closed, on purpose.
const STAY_OPEN: [&str; 8] = [
    // Search engines read an error on it as "the whole site is off limits".
    "/robots.txt",
    "/pay/{token}",
    // The order a customer is paying: they may be at the gateway when the owner closes the store.
    "/order-success",
    "/order-pay",
    // Carriers report what happened to parcels already sent.
    "/shipping/webhook/{key}",
    // Read-only lists of provinces and streets, which the admin's address forms use too.
    "/address/schema",
    "/address/options",
    "/address/lookup",
];

fn create_app() -> Application {
    app::testing::configure().create()
}

/// A new storefront route must run through `recognize_visitor`, or be listed in [`STAY_OPEN`] by decision.
#[laravel::test(app = create_app)]
async fn every_storefront_route_closes_with_the_store(app: Application) {
    let layer = type_name_of_val(&recognize_visitor);
    let listed: Vec<String> = app
        .routes()
        .iter()
        .filter(|route| !OTHER_AREAS.iter().any(|area| route.uri.starts_with(area)))
        .filter(|route| !STAY_OPEN.contains(&route.uri.as_str()))
        .filter(|route| !route.middleware.iter().any(|name| name == layer))
        .map(|route| format!("{} {} ({})", route.methods.join("|"), route.uri, route.handler))
        .collect();
    assert!(listed.is_empty(), "open during maintenance: {listed:#?}");
    let closed = app
        .routes()
        .iter()
        .filter(|route| route.middleware.iter().any(|name| name == layer))
        .count();
    assert!(closed > 40, "the layer was recognized on {closed} routes only");
}

#[laravel::test(app = create_app)]
async fn webhooks_and_payment_links_still_arrive_while_the_store_is_closed(app: Application) {
    assert_test_database().await;
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status)
         VALUES ('1', 'root', 'localhost', 'en', 'USD', 1) ON CONFLICT (id) DO NOTHING"
    )
    .insert()
    .await
    .unwrap();
    set_active(&AdminStore::root(), false).await.unwrap();
    app.get("/").await.assert_status(503);
    app.get("/product").await.assert_status(503);
    for (path, post) in [
        ("/ext/unknown-service/webhook", true),
        ("/pay/abcdefghijklmnopqrstuvwxyz0123456789", false),
        ("/shipping/webhook/unknown", true),
        ("/up", false),
    ] {
        let answer = if post {
            app.post(path).await
        } else {
            app.get(path).await
        };
        assert_ne!(answer.status().as_u16(), 503, "{path}");
    }
}
