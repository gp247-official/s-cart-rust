//! The route fence check (US-rbac-handler-authorization, MC-security-baseline-release): every route under the
//! admin prefix must run the RBAC middleware and serve a path declared to the registry (or public). Feature-Tests
//! of the core and of every application call it on their real route table, so a crate that mounts an admin
//! route outside `mount_admin` fails the build instead of opening a hole.
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-rbac-admin-route-fence

use std::any::type_name;

use laravel::routing::RouteTable;

use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::infrastructure::middleware::admin_authorize;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;

/// A route under the admin prefix that escapes the fence.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnfencedRoute {
    /// Methods and URI, as `route:list` shows them (`GET /gp247_admin/reports`).
    pub route: String,
    /// What is wrong with it.
    pub problem: &'static str,
}

/// Routes under `prefix` (`/gp247_admin`) that do not run the RBAC middleware or serve an undeclared path.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
pub fn unfenced_admin_routes(routes: &RouteTable, registry: &AdminRegistry, prefix: &str) -> Vec<UnfencedRoute> {
    let prefix = normalize_prefix(prefix);
    let fence = type_name::<admin_authorize>();
    let mut found = Vec::new();
    for info in routes.iter() {
        let Some(rest) = below_prefix(&prefix, &info.uri) else {
            continue;
        };
        let route = format!("{} {}", info.methods.join("|"), info.uri);
        if !info.middleware.iter().any(|name| name == fence) {
            found.push(UnfencedRoute {
                route: route.clone(),
                problem: "does not run the RBAC middleware (mount it with `mount_admin`)",
            });
        }
        let declared = AdminPath::parse(rest).is_ok_and(|path| registry.declares(&path) || registry.is_public(&path));
        if !declared {
            found.push(UnfencedRoute {
                route,
                problem: "serves a path no crate declared to the admin registry",
            });
        }
    }
    found
}

/// The part of `uri` below `prefix`, or `None` outside the admin area.
fn below_prefix<'a>(prefix: &str, uri: &'a str) -> Option<&'a str> {
    if prefix.is_empty() {
        return Some(uri);
    }
    let rest = uri.strip_prefix(prefix)?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_uris_at_or_below_the_prefix_belong_to_the_admin_area() {
        assert_eq!(below_prefix("/gp247_admin", "/gp247_admin"), Some(""));
        assert_eq!(below_prefix("/gp247_admin", "/gp247_admin/config"), Some("/config"));
        assert_eq!(below_prefix("/gp247_admin", "/gp247_adminx"), None);
        assert_eq!(below_prefix("/gp247_admin", "/shop"), None);
        assert_eq!(
            below_prefix("", "/shop"),
            Some("/shop"),
            "without a prefix every route is admin"
        );
    }
}
