//! Admin paths, menu and routes of payment requests; the public payment link page.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-admin-screen
// @aidlc-story US-payment-request-public-pay-page
// @aidlc-adr ADR-payment-request-admin-and-pay-page

use laravel::config::Config;
use laravel::container::Registrar;
use laravel::routing::Router;

/// Admin path of the screen.
pub const SCREEN_PATH: &str = "payment_request";
/// Admin path naming the permission to move money out; declared only, no route answers it.
pub const SETTLE_OUT_PATH: &str = "payment_request_settle_out";
/// Admin path patterns of the Unit.
pub const ADMIN_PATHS: [&str; 3] = [SCREEN_PATH, "payment_request/*", SETTLE_OUT_PATH];

/// Declares the admin paths and the menu entry.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub fn declare_admin(config: &mut Config) {
    use gp247_core::admin_shell::application::registry::admin_slots;
    use gp247_core::admin_shell::domain::registry::MenuItem;

    let slots = admin_slots(config);
    slots.routes(ADMIN_PATHS);
    slots.menu(
        MenuItem::link(
            "system.payment_request",
            "admin.menu_titles.payment_request",
            SCREEN_PATH,
        )
        .parent("system")
        .icon("credit-card")
        .order(60),
    );
}

/// Requests per minute and address on the payment link page (PHP `throttle:30,1`).
pub const PAY_PER_MINUTE: u32 = 30;

/// Mounts the admin routes behind the admin fence (RBAC on `payment_request/*`; money out checked again in handlers).
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub fn mount_admin(app: &mut Registrar, enabled: bool) {
    use super::admin;
    gp247_core::admin_shell::infrastructure::routes::mount_admin(
        app,
        enabled,
        |_| {},
        |route| {
            route.get("/payment_request", admin::index);
            route.post("/payment_request", admin::store);
            route.get("/payment_request/create", admin::create_page);
            route.get("/payment_request/{id}", admin::show);
            route.post("/payment_request/{id}", admin::update);
            route.post("/payment_request/{id}/manual", admin::record);
            route.post("/payment_request/{id}/cancel", admin::cancel_request);
            route.post("/payment_request/{id}/link", admin::link);
            route.post("/payment_request/{id}/refund", admin::refund);
            route.post("/payment_request/{id}/source_refund", admin::source_refund);
        },
    );
}

/// Storefront routes: the payment link page, throttled per address.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub fn web(route: &mut Router) {
    use laravel::http::middleware::Throttle;
    route
        .get("/pay/{token}", super::pay::show)
        .middleware(Throttle::per_minute(PAY_PER_MINUTE).bucket("payment-pay"));
    route
        .post("/pay/{token}", super::pay::collect)
        .middleware(Throttle::per_minute(PAY_PER_MINUTE).bucket("payment-pay"));
}
