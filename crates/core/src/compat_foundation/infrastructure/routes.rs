//! Route seam shared by every GP247 crate (ADR-compat-foundation-package-route-config): a crate mounts its
//! routes under a configurable prefix and only when its switch is on, so an application can move a crate's
//! screens or replace them with its own routes without a duplicate-route boot error.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-developer-route-override
// @aidlc-adr ADR-compat-foundation-package-route-config

use laravel::container::Registrar;
use laravel::routing::Router;

use super::provider::CoreConfig;

/// URL prefix in the form the router expects: `""` for the site root, otherwise `/segment[/segment]`
/// without a trailing slash (`"gp247_admin"`, `"/gp247_admin/"` and `" gp247_admin "` all give `/gp247_admin`).
pub fn normalize_prefix(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("/{trimmed}")
    }
}

/// Whether the normalized `prefix` is the admin area `admin` (normalized) or lies inside it.
pub fn is_within_admin(prefix: &str, admin: &str) -> bool {
    !admin.is_empty() && (prefix == admin || prefix.strip_prefix(admin).is_some_and(|rest| rest.starts_with('/')))
}

/// Registers a crate's web routes under `prefix`, or nothing when `enabled` is false.
///
/// # Panics
///
/// At start, when `prefix` lies inside the admin area while the core's admin routes are on: such routes would
/// skip the admin sign-in and authorization, so they must be mounted with `admin_shell::mount_admin`. An
/// application that turned the core's routes off (`GP247_CORE_ROUTES=false`) may mount its own admin there.
///
/// AI-DLC: unit compat-foundation · story US-CMP-developer-route-override
pub fn mount_web(app: &mut Registrar, prefix: &str, enabled: bool, routes: impl FnOnce(&mut Router) + 'static) {
    if !enabled {
        return;
    }
    let prefix = normalize_prefix(prefix);
    let core = app.config().section::<CoreConfig>();
    let admin = normalize_prefix(&core.admin_prefix);
    assert!(
        !(core.routes_enabled && is_within_admin(&prefix, &admin)),
        "routes under the admin prefix `{admin}` must be mounted with `admin_shell::mount_admin` (got prefix `{prefix}`)"
    );
    mount_prefixed(app, prefix, routes);
}

/// Registers routes that know no visitor under `prefix`: no session, no cookie, no CSRF check. For public files, which a cache
/// in front of the site may keep and hand to somebody else.
///
/// AI-DLC: unit compat-foundation · story US-CMP-developer-route-override
pub fn mount_public(app: &mut Registrar, prefix: &str, enabled: bool, routes: impl FnOnce(&mut Router) + 'static) {
    if !enabled {
        return;
    }
    let prefix = normalize_prefix(prefix);
    app.routing().routes(move |route| {
        if prefix.is_empty() {
            routes(route);
        } else {
            route.prefix(&prefix).group(routes);
        }
    });
}

/// Registers web routes under an already normalized `prefix`, without the admin-area check (the admin shell
/// mounts its own guarded groups through this).
pub(crate) fn mount_prefixed(app: &mut Registrar, prefix: String, routes: impl FnOnce(&mut Router) + 'static) {
    app.routing().web(move |route| {
        if prefix.is_empty() {
            routes(route);
        } else {
            route.prefix(&prefix).group(routes);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_are_normalized_to_a_leading_slash_without_trailing_slash() {
        assert_eq!(normalize_prefix(""), "");
        assert_eq!(normalize_prefix(" / "), "");
        assert_eq!(normalize_prefix("gp247_admin"), "/gp247_admin");
        assert_eq!(normalize_prefix("/gp247_admin/"), "/gp247_admin");
        assert_eq!(normalize_prefix(" shop/admin "), "/shop/admin");
    }

    #[test]
    fn a_prefix_is_inside_the_admin_area_only_on_a_segment_boundary() {
        assert!(is_within_admin("/gp247_admin", "/gp247_admin"));
        assert!(is_within_admin("/gp247_admin/reports", "/gp247_admin"));
        assert!(!is_within_admin("/gp247_adminx", "/gp247_admin"));
        assert!(!is_within_admin("", "/gp247_admin"));
        assert!(!is_within_admin("/shop", ""));
    }
}
