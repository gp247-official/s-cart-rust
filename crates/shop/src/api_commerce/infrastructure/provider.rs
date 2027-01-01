//! Wiring: the switch, the routes and the daily cleaning of carts nobody comes back to.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-checkout-switch
// @aidlc-story US-api-commerce-guest-cart-token

use gp247_core::compat_foundation::application::api::switches::api_switches;
use gp247_core::compat_foundation::infrastructure::api::mount_api;
use laravel::config::Config;
use laravel::container::Registrar;

use super::gates::{CartRequests, ORDERING, order_limit, ordering_on};
use super::{cart, checkout, orders, place};
use crate::api_commerce::application::kept::sweep;
use crate::compat_foundation::infrastructure::api::gates::{confirmed_address, store_open};
use crate::compat_foundation::infrastructure::api::guard::CustomerApiGuard;

/// Scheduled task removing forgotten carts.
pub const SWEEP_TASK: &str = "gp247-api-carts-sweep";

/// Declares the switch.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-switch
pub fn config(config: &mut Config) {
    api_switches(config).add(ORDERING);
}

/// Mounts the routes.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
pub fn routes(app: &mut Registrar) {
    app.instance(CartRequests::default());
    mount_api(app, |api| {
        api.customer_or_guest::<CustomerApiGuard>(|route| {
            route.middleware(store_open).group(|route| {
                route.get("/cart", cart::show);
                route.post("/cart/items", cart::add);
                route.patch("/cart/items/{rowId}", cart::update);
                route.delete("/cart/items/{rowId}", cart::remove);
                route.get("/checkout", checkout::show);
                route.put("/checkout/address", checkout::address);
                route.get("/checkout/shipping-methods", checkout::shipping_methods);
                route.put("/checkout/shipping-method", checkout::select_shipping);
                route.get("/checkout/payment-methods", checkout::payment_methods);
                route.put("/checkout/payment-method", checkout::select_payment);
                route.get("/checkout/totals", checkout::totals);
            });
            // WHY not behind the gate above: an order that was made is told again in a closed store too.
            route
                .post("/checkout/place", place::place_order)
                .middleware(order_limit)
                .middleware(ordering_on);
            route.get("/orders/{id}/payment", orders::guest_payment);
            route.post("/orders/{id}/cancel", orders::guest_cancel);
        });
        api.customer::<CustomerApiGuard>(|route| {
            route.middleware(confirmed_address).group(|route| {
                route.get("/member/orders/{id}/payment", orders::member_payment);
                route.post("/member/orders/{id}/cancel", orders::member_cancel);
            });
        });
    });
}

/// Registers the cleaning.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-guest-cart-token
pub fn schedule(app: &mut Registrar) {
    app.schedule()
        .call(|| async {
            match sweep().await {
                Ok(gone) if gone > 0 => tracing::info!(gone, "forgotten carts of applications removed"),
                Ok(_) => {}
                Err(error) => laravel::report(error),
            }
        })
        .name(SWEEP_TASK)
        .daily()
        .on_one_runner();
}
