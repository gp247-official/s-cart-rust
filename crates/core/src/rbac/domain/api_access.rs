//! How an admin API route declares the admin screen whose permission it needs (US-RBAC-api-route-permission;
//! core part only — the token guard and middleware come with the admin API bolt).
//!
//! S-Cart PHP declares `api.admin:<admin route>[,write]`. Rust routes have no names, so a route declares the
//! admin **path** of the screen; reading routes are checked as viewing the screen (`GET`), writing routes as an
//! action on it (`POST`), through the same [`decide`](super::decision::decide) as the web.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-story US-RBAC-004
// @aidlc-adr ADR-rbac-single-authorization-decision

use super::http_uri::AccessMethod;

/// The admin screen an admin API route is authorized as.
///
/// AI-DLC: unit rbac · story US-RBAC-api-route-permission
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiRouteAccess {
    /// Admin path of the screen, without the admin prefix (`shop_order`).
    pub admin_path: String,
    /// The route changes data.
    pub write: bool,
}

impl ApiRouteAccess {
    /// A reading route authorized as viewing `admin_path`.
    pub fn read(admin_path: impl Into<String>) -> Self {
        Self {
            admin_path: admin_path.into(),
            write: false,
        }
    }

    /// A writing route authorized as an action on `admin_path`.
    pub fn write(admin_path: impl Into<String>) -> Self {
        Self {
            admin_path: admin_path.into(),
            write: true,
        }
    }

    /// The method the route is checked as, whatever HTTP method it uses.
    pub const fn method(&self) -> AccessMethod {
        if self.write {
            AccessMethod::Write
        } else {
            AccessMethod::Read
        }
    }
}

/// The access an admin API route is checked as: its declaration, or nothing — which refuses the route
/// (fail-closed: an undeclared admin API route is never served).
///
/// AI-DLC: unit rbac · story US-RBAC-api-route-permission
pub fn api_route_access(declared: Option<&ApiRouteAccess>) -> Option<(AccessMethod, &str)> {
    declared.map(|access| (access.method(), access.admin_path.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_routes_are_checked_as_viewing_or_acting_on_their_screen() {
        let read = ApiRouteAccess::read("shop_order");
        assert_eq!(api_route_access(Some(&read)), Some((AccessMethod::Read, "shop_order")));
        let write = ApiRouteAccess::write("shop_order");
        assert_eq!(
            api_route_access(Some(&write)),
            Some((AccessMethod::Write, "shop_order"))
        );
    }

    #[test]
    fn an_undeclared_api_route_is_refused() {
        assert_eq!(api_route_access(None), None);
    }
}
