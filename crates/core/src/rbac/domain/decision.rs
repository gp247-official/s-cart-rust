//! The single authorization decision of an admin request (ADR-rbac-single-authorization-decision, decision 2;
//! ADR-rbac-admin-route-fence). It replaces S-Cart PHP's two layers (`PermissionMiddleware` and the Livewire
//! action authorizer): in Rust every screen and action is its own route, so one check per request suffices.
//! Action fences run before it in the application layer (ADR-rbac-action-fence-seam).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-001
// @aidlc-story US-rbac-handler-authorization
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-adr ADR-rbac-single-authorization-decision
// @aidlc-adr ADR-rbac-admin-route-fence

use super::http_uri::{AccessMethod, HttpUri};

/// Who asks: an administrator's account state, special roles and effective permissions (the permissions of
/// their roles and those granted directly).
///
/// AI-DLC: unit rbac · story US-RBAC-001
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subject {
    /// The account may sign in (`status` active).
    pub active: bool,
    /// Holds the `administrator` role: every declared admin path.
    pub administrator: bool,
    /// Holds the `view.all` role: every declared admin path, reading only.
    pub view_all: bool,
    /// Effective permissions.
    pub permissions: Vec<HttpUri>,
}

impl Subject {
    /// Whether some effective permission grants `method` on `path` (or names the route `template`).
    pub fn granted(&self, method: AccessMethod, path: &str, template: Option<&str>) -> bool {
        self.permissions
            .iter()
            .any(|permission| permission.matches(method, path, template))
    }
}

/// What the admin registry says about the requested path.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PathPolicy {
    /// Some crate declared the path as an admin screen.
    pub declared: bool,
    /// The path is open to guests (sign-in screens).
    pub public: bool,
    /// Only administrators may open it, whatever their other roles grant.
    pub administrator_only: bool,
    /// `view.all` may not open it, not even to read.
    pub view_all_denied: bool,
    /// Every signed-in administrator may open it (their own account, the landing and denial pages).
    pub always_allow: bool,
}

/// An admin request to decide.
///
/// AI-DLC: unit rbac · story US-RBAC-001
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessRequest<'a> {
    /// Read or write.
    pub method: AccessMethod,
    /// Full admin path, prefix included (`gp247_admin/config/general`), as permissions store it.
    pub path: &'a str,
    /// Route template (`/gp247_admin/config/{form}`), when known.
    pub template: Option<&'a str>,
    /// What the registry says about the path.
    pub policy: PathPolicy,
}

/// Why a request was allowed or refused; names follow S-Cart PHP where it has one.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// No crate declared the path (fail-closed, even for administrators).
    Undeclared,
    /// A guest page.
    Public,
    /// A declared admin path asked for without a signed-in administrator.
    Unauthenticated,
    /// The account is locked.
    Inactive,
    /// The `administrator` role.
    Administrator,
    /// An administrator-only path asked for by someone else.
    AdministratorOnly,
    /// A page every signed-in administrator may open.
    AlwaysAllow,
    /// `view.all` reading.
    ViewAllRead,
    /// `view.all` writing, or opening a path closed to it.
    ViewAllCannotMutate,
    /// An effective permission grants the request.
    Permission,
    /// No effective permission grants the request.
    NoPermission,
    /// An action fence vetoed the request with this reason.
    ActionFence(String),
    /// An action fence failed (error or panic); fences fail closed.
    ActionFenceError,
}

impl Reason {
    /// Short machine name for logs and events (`no_permission`, `action_fence:<reason>`).
    pub fn code(&self) -> String {
        match self {
            Self::Undeclared => "undeclared".into(),
            Self::Public => "public".into(),
            Self::Unauthenticated => "unauthenticated".into(),
            Self::Inactive => "inactive".into(),
            Self::Administrator => "administrator".into(),
            Self::AdministratorOnly => "administrator_only".into(),
            Self::AlwaysAllow => "always_allow".into(),
            Self::ViewAllRead => "view_all_read".into(),
            Self::ViewAllCannotMutate => "view_all_cannot_mutate".into(),
            Self::Permission => "permission".into(),
            Self::NoPermission => "no_permission".into(),
            Self::ActionFence(reason) => format!("action_fence:{reason}"),
            Self::ActionFenceError => "action_fence_error".into(),
        }
    }
}

/// The outcome of [`decide`].
///
/// AI-DLC: unit rbac · story US-RBAC-001
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// The request may run.
    Allow(Reason),
    /// The request is refused.
    Deny(Reason),
}

impl Decision {
    /// Whether the request may run.
    pub const fn is_allowed(&self) -> bool {
        matches!(self, Self::Allow(_))
    }

    /// The reason of the decision.
    pub const fn reason(&self) -> &Reason {
        match self {
            Self::Allow(reason) | Self::Deny(reason) => reason,
        }
    }
}

/// Decides whether `subject` (none for a guest) may make `request`.
///
/// Order: undeclared path → refused; guest page → allowed; no subject → refused; locked account → refused;
/// administrator → allowed; administrator-only path → refused; always-allowed page → allowed (before
/// `view.all`, since signing out and changing one's password are writes); `view.all` → reads of paths not
/// closed to it allowed, the rest refused; an effective permission → allowed; otherwise refused.
///
/// AI-DLC: unit rbac · story US-RBAC-001
pub fn decide(subject: Option<&Subject>, request: &AccessRequest<'_>) -> Decision {
    let policy = request.policy;
    if !policy.declared {
        return if policy.public {
            Decision::Allow(Reason::Public)
        } else {
            Decision::Deny(Reason::Undeclared)
        };
    }
    let Some(subject) = subject else {
        return Decision::Deny(Reason::Unauthenticated);
    };
    if !subject.active {
        return Decision::Deny(Reason::Inactive);
    }
    if subject.administrator {
        return Decision::Allow(Reason::Administrator);
    }
    if policy.administrator_only {
        return Decision::Deny(Reason::AdministratorOnly);
    }
    if policy.always_allow {
        return Decision::Allow(Reason::AlwaysAllow);
    }
    if subject.view_all {
        return if request.method == AccessMethod::Read && !policy.view_all_denied {
            Decision::Allow(Reason::ViewAllRead)
        } else {
            Decision::Deny(Reason::ViewAllCannotMutate)
        };
    }
    if subject.granted(request.method, request.path, request.template) {
        Decision::Allow(Reason::Permission)
    } else {
        Decision::Deny(Reason::NoPermission)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECLARED: PathPolicy = PathPolicy {
        declared: true,
        public: false,
        administrator_only: false,
        view_all_denied: false,
        always_allow: false,
    };

    fn staff(http_uri: &str) -> Subject {
        Subject {
            active: true,
            permissions: vec![HttpUri::parse_strict(http_uri).unwrap()],
            ..Subject::default()
        }
    }

    fn request(method: AccessMethod, path: &str, policy: PathPolicy) -> AccessRequest<'_> {
        AccessRequest {
            method,
            path,
            template: None,
            policy,
        }
    }

    fn administrator() -> Subject {
        Subject {
            active: true,
            administrator: true,
            ..Subject::default()
        }
    }

    fn view_all() -> Subject {
        Subject {
            active: true,
            view_all: true,
            ..Subject::default()
        }
    }

    #[test]
    fn an_undeclared_path_is_refused_even_to_administrators() {
        let undeclared = request(AccessMethod::Read, "gp247_admin/x", PathPolicy::default());
        assert_eq!(
            decide(Some(&administrator()), &undeclared),
            Decision::Deny(Reason::Undeclared)
        );
        assert_eq!(decide(None, &undeclared), Decision::Deny(Reason::Undeclared));
    }

    #[test]
    fn guest_pages_are_open_and_admin_pages_need_a_subject() {
        let public = PathPolicy {
            declared: false,
            public: true,
            ..PathPolicy::default()
        };
        assert_eq!(
            decide(None, &request(AccessMethod::Write, "gp247_admin/auth/login", public)),
            Decision::Allow(Reason::Public)
        );
        assert_eq!(
            decide(None, &request(AccessMethod::Read, "gp247_admin", DECLARED)),
            Decision::Deny(Reason::Unauthenticated)
        );
    }

    #[test]
    fn a_locked_account_is_refused_before_any_role() {
        let locked = Subject {
            active: false,
            ..administrator()
        };
        assert_eq!(
            decide(Some(&locked), &request(AccessMethod::Read, "gp247_admin", DECLARED)),
            Decision::Deny(Reason::Inactive)
        );
    }

    #[test]
    fn administrators_open_every_declared_path_including_administrator_only_ones() {
        let only = PathPolicy {
            administrator_only: true,
            ..DECLARED
        };
        let decision = decide(
            Some(&administrator()),
            &request(AccessMethod::Write, "gp247_admin/x", only),
        );
        assert_eq!(decision, Decision::Allow(Reason::Administrator));
        assert!(decision.is_allowed());
    }

    #[test]
    fn administrator_only_paths_are_refused_to_everyone_else_whatever_they_hold() {
        let only = PathPolicy {
            administrator_only: true,
            ..DECLARED
        };
        let req = request(AccessMethod::Read, "gp247_admin/x", only);
        assert_eq!(
            decide(Some(&staff("ANY::gp247_admin/*")), &req),
            Decision::Deny(Reason::AdministratorOnly)
        );
        assert_eq!(
            decide(Some(&view_all()), &req),
            Decision::Deny(Reason::AdministratorOnly)
        );
    }

    #[test]
    fn always_allowed_pages_open_to_every_signed_in_administrator_even_view_all_writing() {
        let always = PathPolicy {
            always_allow: true,
            ..DECLARED
        };
        let logout = request(AccessMethod::Write, "gp247_admin/auth/logout", always);
        assert_eq!(decide(Some(&view_all()), &logout), Decision::Allow(Reason::AlwaysAllow));
        assert_eq!(
            decide(Some(&staff("GET::gp247_admin")), &logout),
            Decision::Allow(Reason::AlwaysAllow)
        );
    }

    #[test]
    fn view_all_reads_but_never_writes_nor_opens_paths_closed_to_it() {
        let read = request(AccessMethod::Read, "gp247_admin/config", DECLARED);
        assert_eq!(decide(Some(&view_all()), &read), Decision::Allow(Reason::ViewAllRead));
        let write = request(AccessMethod::Write, "gp247_admin/config", DECLARED);
        assert_eq!(
            decide(Some(&view_all()), &write),
            Decision::Deny(Reason::ViewAllCannotMutate)
        );
        let closed = PathPolicy {
            view_all_denied: true,
            ..DECLARED
        };
        assert_eq!(
            decide(Some(&view_all()), &request(AccessMethod::Read, "gp247_admin/x", closed)),
            Decision::Deny(Reason::ViewAllCannotMutate)
        );
    }

    #[test]
    fn staff_open_what_their_permissions_grant_and_nothing_else() {
        let subject = staff("GET::gp247_admin,ANY::gp247_admin/config/*");
        assert_eq!(
            decide(Some(&subject), &request(AccessMethod::Read, "gp247_admin", DECLARED)),
            Decision::Allow(Reason::Permission)
        );
        assert_eq!(
            decide(
                Some(&subject),
                &request(AccessMethod::Write, "gp247_admin/config/general", DECLARED)
            ),
            Decision::Allow(Reason::Permission)
        );
        let denied = decide(
            Some(&subject),
            &request(AccessMethod::Read, "gp247_admin/server_info", DECLARED),
        );
        assert_eq!(denied, Decision::Deny(Reason::NoPermission));
        assert!(!denied.is_allowed());
        assert_eq!(denied.reason(), &Reason::NoPermission);
    }

    #[test]
    fn a_subject_without_permissions_opens_nothing() {
        let nobody = Subject {
            active: true,
            ..Subject::default()
        };
        assert_eq!(
            decide(Some(&nobody), &request(AccessMethod::Read, "gp247_admin", DECLARED)),
            Decision::Deny(Reason::NoPermission)
        );
    }

    #[test]
    fn the_route_template_reaches_the_permissions() {
        let subject = staff("POST::gp247_admin/config/{form}");
        let req = AccessRequest {
            template: Some("/gp247_admin/config/{form}"),
            ..request(AccessMethod::Write, "gp247_admin/config/general", DECLARED)
        };
        assert_eq!(decide(Some(&subject), &req), Decision::Allow(Reason::Permission));
    }

    #[test]
    fn reason_codes_are_stable_names() {
        let codes = [
            (Reason::Undeclared, "undeclared"),
            (Reason::Public, "public"),
            (Reason::Unauthenticated, "unauthenticated"),
            (Reason::Inactive, "inactive"),
            (Reason::Administrator, "administrator"),
            (Reason::AdministratorOnly, "administrator_only"),
            (Reason::AlwaysAllow, "always_allow"),
            (Reason::ViewAllRead, "view_all_read"),
            (Reason::ViewAllCannotMutate, "view_all_cannot_mutate"),
            (Reason::Permission, "permission"),
            (Reason::NoPermission, "no_permission"),
            (Reason::ActionFence("store".into()), "action_fence:store"),
            (Reason::ActionFenceError, "action_fence_error"),
        ];
        for (reason, code) in codes {
            assert_eq!(reason.code(), code);
        }
    }
}
