//! Mounts the writes, each behind the permission to change something on the screen it stands for.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-order-status

use gp247_core::compat_foundation::infrastructure::api::mount_api;
use gp247_core::rbac::domain::api_access::ApiRouteAccess;
use laravel::container::Registrar;

use super::{customers, orders, products, stock};

/// Mounts the routes.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-order-status
pub fn routes(app: &mut Registrar) {
    mount_api(app, |api| {
        api.admin(ApiRouteAccess::write("order"), |route| {
            route.post("/order/{id}/status", orders::status);
            route.post("/order/{id}/shipping", orders::shipping);
            route.post("/order/{id}/notes", orders::note);
        });
        api.admin(ApiRouteAccess::write("product"), |route| {
            route.patch("/product/{id}", products::update);
            route.post("/product/{id}/stock", stock::single);
            route.post("/stock/batch", stock::batch);
        });
        api.admin(ApiRouteAccess::write("customer"), |route| {
            route.patch("/customer/{id}", customers::update);
        });
    });
}
