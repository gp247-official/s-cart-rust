//! Permission flags a crate declares with its admin paths (ADR-rbac-admin-route-fence, decision 2).
//!
//! S-Cart PHP keeps these lists inside the core's `PermissionMiddleware` (administrator-only paths, paths closed
//! to `view.all`, always-allowed routes) and the route picker. In Rust the core must not know other crates'
//! paths (NFR-MAINT-core-independent), so each crate flags its own patterns when it declares them.
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-admin-route-fence
// @aidlc-adr ADR-rbac-permission-route-picker

use super::admin_path::AdminPathPattern;

/// How the Permissions screen offers a declared pattern (display only, never enforcement).
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PickerDisplay {
    /// A group wildcard plus one entry per method of the routes below it.
    #[default]
    Normal,
    /// Only the group wildcard (`ANY::<prefix>/<group>/*`): its routes are guarded as a whole.
    WildcardOnly,
    /// Not offered (pages every administrator may open anyway).
    Hidden,
}

/// Permission flags of a declared admin path pattern.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct RouteFlags {
    /// Only administrators may open the paths.
    pub administrator_only: bool,
    /// `view.all` may not open the paths, not even to read.
    pub view_all_denied: bool,
    /// Every signed-in administrator may open the paths (their own account, landing and denial pages).
    pub always_allow: bool,
    /// How the Permissions screen offers the pattern.
    pub picker: PickerDisplay,
}

impl RouteFlags {
    /// Whether both sets of flags authorize alike (the picker display is presentation only).
    pub const fn enforces_like(&self, other: &Self) -> bool {
        self.administrator_only == other.administrator_only
            && self.view_all_denied == other.view_all_denied
            && self.always_allow == other.always_allow
    }

    /// Whether the flags contradict each other (always allowed yet restricted).
    pub const fn contradictory(&self) -> bool {
        self.always_allow && (self.administrator_only || self.view_all_denied)
    }
}

/// An admin path pattern with its permission flags, as a crate declares it.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteRule {
    pub(crate) pattern: String,
    pub(crate) flags: RouteFlags,
}

impl RouteRule {
    /// An admin path pattern without flags: opened by whoever holds a matching permission.
    pub fn new(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            flags: RouteFlags::default(),
        }
    }

    /// Only administrators may open the paths.
    #[must_use]
    pub const fn administrator_only(mut self) -> Self {
        self.flags.administrator_only = true;
        self
    }

    /// `view.all` may not open the paths.
    #[must_use]
    pub const fn view_all_denied(mut self) -> Self {
        self.flags.view_all_denied = true;
        self
    }

    /// Every signed-in administrator may open the paths; hidden from the Permissions screen.
    #[must_use]
    pub const fn always_allow(mut self) -> Self {
        self.flags.always_allow = true;
        self.flags.picker = PickerDisplay::Hidden;
        self
    }

    /// How the Permissions screen offers the pattern.
    #[must_use]
    pub const fn picker(mut self, picker: PickerDisplay) -> Self {
        self.flags.picker = picker;
        self
    }
}

/// A declared pattern with its flags, in the locked registry.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredRoute {
    /// The parsed pattern.
    pub pattern: AdminPathPattern,
    /// Its flags.
    pub flags: RouteFlags,
}

/// Whether some admin path is covered by both patterns.
pub fn overlaps(a: &AdminPathPattern, b: &AdminPathPattern) -> bool {
    let below = |path: &str, base: &str| path.strip_prefix(base).is_some_and(|rest| rest.starts_with('/'));
    match (a.is_wildcard(), b.is_wildcard()) {
        (false, false) => a.base() == b.base(),
        (true, false) => below(b.base(), a.base()),
        (false, true) => below(a.base(), b.base()),
        (true, true) => a.base() == b.base() || below(a.base(), b.base()) || below(b.base(), a.base()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(raw: &str) -> AdminPathPattern {
        AdminPathPattern::parse(raw).unwrap()
    }

    #[test]
    fn builders_set_the_flags() {
        let rule = RouteRule::new("system_alerts").administrator_only().view_all_denied();
        assert!(rule.flags.administrator_only && rule.flags.view_all_denied);
        assert_eq!(rule.flags.picker, PickerDisplay::Normal);
        let always = RouteRule::new("auth/logout").always_allow();
        assert!(always.flags.always_allow);
        assert_eq!(always.flags.picker, PickerDisplay::Hidden);
        let media = RouteRule::new("media/*").picker(PickerDisplay::WildcardOnly);
        assert_eq!(media.flags.picker, PickerDisplay::WildcardOnly);
        assert!(!RouteRule::new("x").flags.contradictory());
        assert!(
            RouteRule::new("x")
                .always_allow()
                .administrator_only()
                .flags
                .contradictory()
        );
        assert!(
            RouteRule::new("x")
                .always_allow()
                .view_all_denied()
                .flags
                .contradictory()
        );
    }

    #[test]
    fn patterns_overlap_when_some_path_is_covered_by_both() {
        assert!(overlaps(&pattern("config"), &pattern("config")));
        assert!(!overlaps(&pattern("config"), &pattern("configx")));
        assert!(
            !overlaps(&pattern("config"), &pattern("config/*")),
            "a wildcard does not cover its base"
        );
        assert!(overlaps(&pattern("config/*"), &pattern("config/general")));
        assert!(overlaps(&pattern("config/general"), &pattern("config/*")));
        assert!(overlaps(&pattern("config/*"), &pattern("config/*")));
        assert!(overlaps(&pattern("config/*"), &pattern("config/a/*")));
        assert!(overlaps(&pattern("config/a/*"), &pattern("config/*")));
        assert!(!overlaps(&pattern("config/*"), &pattern("configx/*")));
    }
}
