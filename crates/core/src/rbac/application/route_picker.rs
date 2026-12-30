//! Route picker of the Permissions screen (US-RBAC-003, ADR-rbac-permission-route-picker): the `http_uri` entries
//! an owner may pick, built from the admin paths the installed crates declared. Each declared pattern offers a
//! read entry (`GET::`) and an all-methods entry (`ANY::`); "wildcard only" patterns offer only the group wildcard;
//! hidden, always-allowed and public paths are not offered. Display only: enforcement never reads this list.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker

use serde::Serialize;

use crate::admin_shell::domain::route_rule::{DeclaredRoute, PickerDisplay};

/// One entry the picker offers.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PickerEntry {
    /// The `http_uri` entry (`GET::gp247_admin/role`).
    pub value: String,
    /// `GET` or `ANY`.
    pub method: &'static str,
    /// The admin path pattern below the prefix (`role/*`).
    pub path: String,
}

/// The entries of the declared `routes` under `prefix` (`gp247_admin`, no slashes), in declaration order.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub fn picker_entries(routes: &[DeclaredRoute], prefix: &str) -> Vec<PickerEntry> {
    let mut entries: Vec<PickerEntry> = Vec::new();
    for route in routes {
        if route.flags.always_allow || route.flags.picker == PickerDisplay::Hidden {
            continue;
        }
        let path = route.pattern.to_string();
        let methods: &[&'static str] = if route.flags.picker == PickerDisplay::WildcardOnly {
            if !route.pattern.is_wildcard() {
                continue;
            }
            &["ANY"]
        } else {
            &["GET", "ANY"]
        };
        for &method in methods {
            let full = if path.is_empty() {
                prefix.to_string()
            } else if prefix.is_empty() {
                path.clone()
            } else {
                format!("{prefix}/{path}")
            };
            let value = format!("{method}::{full}");
            if !entries.iter().any(|entry| entry.value == value) {
                entries.push(PickerEntry {
                    value,
                    method,
                    path: path.clone(),
                });
            }
        }
    }
    entries
}

/// The stored entries the picker does not offer (typed by hand, or left by a removed plugin): the form shows them
/// as custom entries and keeps them when saving, so the picker never drops a grant silently.
pub fn custom_entries(stored: &str, offered: &[PickerEntry]) -> Vec<String> {
    stored
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .filter(|entry| !offered.iter().any(|offer| offer.value.eq_ignore_ascii_case(entry)))
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin_shell::domain::admin_path::AdminPathPattern;
    use crate::admin_shell::domain::route_rule::RouteFlags;

    fn route(pattern: &str, flags: RouteFlags) -> DeclaredRoute {
        DeclaredRoute {
            pattern: AdminPathPattern::parse(pattern).unwrap(),
            flags,
        }
    }

    #[test]
    fn declared_paths_offer_a_read_and_an_all_methods_entry() {
        let routes = [
            route("role", RouteFlags::default()),
            route("role/*", RouteFlags::default()),
            route(
                "media/*",
                RouteFlags {
                    picker: PickerDisplay::WildcardOnly,
                    ..RouteFlags::default()
                },
            ),
            route(
                "media",
                RouteFlags {
                    picker: PickerDisplay::WildcardOnly,
                    ..RouteFlags::default()
                },
            ),
            route(
                "auth/logout",
                RouteFlags {
                    always_allow: true,
                    picker: PickerDisplay::Hidden,
                    ..RouteFlags::default()
                },
            ),
            route(
                "secret",
                RouteFlags {
                    picker: PickerDisplay::Hidden,
                    ..RouteFlags::default()
                },
            ),
            route("role", RouteFlags::default()),
        ];
        let values: Vec<String> = picker_entries(&routes, "gp247_admin")
            .into_iter()
            .map(|entry| entry.value)
            .collect();
        assert_eq!(
            values,
            [
                "GET::gp247_admin/role",
                "ANY::gp247_admin/role",
                "GET::gp247_admin/role/*",
                "ANY::gp247_admin/role/*",
                "ANY::gp247_admin/media/*",
            ]
        );
    }

    #[test]
    fn the_home_path_and_an_empty_prefix_join_cleanly() {
        let routes = [route("", RouteFlags::default()), route("x", RouteFlags::default())];
        let values: Vec<String> = picker_entries(&routes, "gp247_admin")
            .into_iter()
            .map(|e| e.value)
            .collect();
        assert_eq!(values[0], "GET::gp247_admin");
        let bare: Vec<String> = picker_entries(&routes, "").into_iter().map(|e| e.value).collect();
        assert_eq!(bare[2], "GET::x");
    }

    #[test]
    fn stored_entries_outside_the_picker_are_kept_as_custom() {
        let offered = picker_entries(&[route("role", RouteFlags::default())], "gp247_admin");
        assert_eq!(
            custom_entries("get::gp247_admin/role, POST::gp247_admin/old_plugin/save,", &offered),
            ["POST::gp247_admin/old_plugin/save"]
        );
    }
}
