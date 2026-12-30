//! Events of `rbac`.
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization

use laravel::event::Event;

/// An admin request was refused; the operation log listens to it.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, Event)]
pub struct AdminAccessDenied {
    /// Administrator who asked, `None` for a guest.
    pub admin_id: Option<String>,
    /// HTTP method of the request.
    pub method: String,
    /// Request path, without the query string; a token in it is masked.
    pub path: String,
    /// Address of the client.
    pub ip: String,
    /// Browser or application of the client, as it names itself.
    pub user_agent: String,
    /// Machine-readable reason ([`crate::rbac::domain::decision::Reason::code`]).
    pub reason: String,
}

/// An administrator account was created on the Administrators screen.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, Event)]
pub struct AdminUserCreated {
    /// Account id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Administrator who created it.
    pub author: String,
}

/// An administrator account was deleted.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, Event)]
pub struct AdminUserDeleted {
    /// Id the account had.
    pub id: String,
    /// Display name it had.
    pub name: String,
    /// Administrator who deleted it.
    pub author: String,
}
