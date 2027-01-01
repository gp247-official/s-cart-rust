//! Authorization of admin requests: the registry's policy for the path, the action fences, then the single
//! decision (ADR-rbac-admin-route-fence, ADR-rbac-single-authorization-decision). It replaces the admin-shell
//! seam `may_open` everywhere: the route middleware, the menu, configuration tabs and widgets.
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization
// @aidlc-story US-RBAC-001
// @aidlc-story US-RBAC-002
// @aidlc-story US-RBAC-action-fence-fail-closed
// @aidlc-adr ADR-rbac-admin-route-fence
// @aidlc-adr ADR-rbac-action-fence-seam

use laravel::auth::Auth;

use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::rbac::application::fence::ActionFences;
use crate::rbac::application::snapshot::RbacStore;
use crate::rbac::domain::decision::{AccessRequest, Decision, PathPolicy, Reason, Subject, decide};
use crate::rbac::domain::http_uri::AccessMethod;

/// What one administrator (or a guest) may open, for the length of a request.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
pub struct AdminAccess {
    registry: AdminRegistry,
    prefix: String,
    subject: Option<Subject>,
}

/// What the signed-in administrator may do, as shared with every admin page (`auth.can`) so React can hide
/// write buttons with the same matching rules (US-RBAC-002). Hiding is a convenience; the server checks.
///
/// AI-DLC: unit rbac · story US-RBAC-002
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanView {
    /// Holds the `administrator` role.
    pub administrator: bool,
    /// Holds the `view.all` role.
    pub view_all: bool,
    /// Normalised `http_uri` entries of the effective permissions, without repeats.
    pub rules: Vec<String>,
}

/// Whether the signed-in user holds the administrator role, for the few choices inside a screen that are not a screen of
/// their own.
///
/// # Errors
///
/// Authentication or database failures.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
pub async fn signed_in_administrator(auth: &Auth<AdminUser>) -> laravel::Result<bool> {
    match auth.user().await? {
        Some(user) => is_administrator(&user).await,
        None => Ok(false),
    }
}

/// Whether `user` holds the `administrator` role.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
pub async fn is_administrator(user: &AdminUser) -> laravel::Result<bool> {
    let access = AdminAccess::for_user(Some(user)).await?;
    Ok(access.can_view().is_some_and(|can| can.administrator))
}

impl AdminAccess {
    /// Loads the subject of `user` (none for a guest) from the RBAC snapshot.
    ///
    /// # Errors
    ///
    /// The container cannot resolve the registry or store, or the grants cannot be read; the request is refused.
    pub async fn for_user(user: Option<&AdminUser>) -> laravel::Result<Self> {
        let registry = (*laravel::resolve::<AdminRegistry>().await?).clone();
        let subject = match user {
            Some(user) => {
                let store = laravel::resolve::<RbacStore>().await?;
                let snapshot = store.current().await.map_err(|error| {
                    tracing::error!(%error, "admin grants cannot be read; request refused");
                    laravel::abort(500)
                })?;
                Some(snapshot.subject_of(&user.id, user.is_active()))
            }
            None => None,
        };
        let config = laravel::config();
        let prefix = normalize_prefix(&config.section::<CoreConfig>().admin_prefix)
            .trim_matches('/')
            .to_string();
        Ok(Self {
            registry,
            prefix,
            subject,
        })
    }

    /// The subject loaded for the request, if signed in.
    pub const fn subject(&self) -> Option<&Subject> {
        self.subject.as_ref()
    }

    /// The grants shared with React, or `None` for a guest or a locked account.
    pub fn can_view(&self) -> Option<CanView> {
        let subject = self.subject.as_ref().filter(|subject| subject.active)?;
        let mut rules: Vec<String> = Vec::new();
        for rule in subject.permissions.iter().flat_map(|uri| uri.rules()) {
            let text = rule.to_string();
            if !rules.contains(&text) {
                rules.push(text);
            }
        }
        Some(CanView {
            administrator: subject.administrator,
            view_all: subject.view_all,
            rules,
        })
    }

    /// The full admin path as permissions store it (`gp247_admin/config/general`).
    pub fn full_path(&self, path: &AdminPath) -> String {
        join_admin_path(&self.prefix, path.as_str())
    }

    /// What the registry says about `path`.
    pub fn policy(&self, path: &AdminPath) -> PathPolicy {
        let flags = self.registry.route_flags(path);
        PathPolicy {
            declared: flags.is_some(),
            public: self.registry.is_public(path),
            administrator_only: flags.is_some_and(|f| f.administrator_only),
            view_all_denied: flags.is_some_and(|f| f.view_all_denied),
            always_allow: flags.is_some_and(|f| f.always_allow),
        }
    }

    /// Whether the administrator may open the screen at `path` (a `GET`), for menus, tabs and widgets. Action
    /// fences do not run here: hiding an entry is a convenience, the request itself is authorized again.
    pub fn may_view(&self, path: &AdminPath) -> bool {
        let full = self.full_path(path);
        let request = AccessRequest {
            method: AccessMethod::Read,
            path: &full,
            template: None,
            policy: self.policy(path),
        };
        decide(self.subject.as_ref(), &request).is_allowed()
    }

    /// Decides a request: `path` is `None` when the request path is not a well-formed admin path (refused).
    /// Fences run first for a signed-in administrator on a declared path, administrators included, except on
    /// always-allowed paths (sign-out, password change, `default`, `deny`).
    pub async fn check(
        &self,
        user: Option<&AdminUser>,
        method: &str,
        path: Option<&AdminPath>,
        template: Option<&str>,
    ) -> laravel::Result<Decision> {
        let Some(path) = path else {
            return Ok(Decision::Deny(Reason::Undeclared));
        };
        let full = self.full_path(path);
        let request = AccessRequest {
            method: AccessMethod::of(method),
            path: &full,
            template,
            policy: self.policy(path),
        };
        // WHY: as in S-Cart PHP, where fences sit in the second layer that always-allowed routes never reach, a
        // broken fence must not trap an administrator: they can still change their password and sign out.
        let fenced = request.policy.declared && !request.policy.always_allow;
        if let Some(user) = user.filter(|_| fenced) {
            let fences = laravel::resolve::<ActionFences>().await?;
            if let Some(reason) = fences.veto(user, &request).await {
                return Ok(Decision::Deny(reason));
            }
        }
        Ok(decide(self.subject.as_ref(), &request))
    }
}

/// `prefix` (without slashes) and an admin path joined as permissions store them.
fn join_admin_path(prefix: &str, path: &str) -> String {
    match (prefix.is_empty(), path.is_empty()) {
        (_, true) => prefix.to_string(),
        (true, false) => path.to_string(),
        (false, false) => format!("{prefix}/{path}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_paths_are_joined_to_the_prefix_as_permissions_store_them() {
        assert_eq!(join_admin_path("gp247_admin", ""), "gp247_admin");
        assert_eq!(
            join_admin_path("gp247_admin", "config/general"),
            "gp247_admin/config/general"
        );
        assert_eq!(join_admin_path("", "config"), "config");
        assert_eq!(join_admin_path("", ""), "");
    }
}
