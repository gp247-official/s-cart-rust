//! Guards that keep the site administrable (S-Cart PHP `GP247_GUARD_ROLES`, `GP247_GUARD_ADMIN`).
//!
//! PHP protects role ids 1 and 2 and the seeded account `AU-AAAAA`. A Rust site has no seeded account (ids are
//! generated, the first administrator comes from `gp247:admin-create`) and its role ids come from a sequence,
//! so the same intent is kept by slug: the `administrator` and `view.all` roles cannot be deleted or renamed,
//! nobody deletes or locks their own account, and the last active administrator keeps the role.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker

/// Slug of the role that opens every declared admin path.
pub const ADMINISTRATOR: &str = "administrator";
/// Slug of the read-only role.
pub const VIEW_ALL: &str = "view.all";

/// Why a change to roles or accounts was refused.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GuardError {
    /// The role is `administrator` or `view.all`.
    #[error("the built-in roles cannot be deleted or renamed")]
    BuiltInRole,
    /// An administrator tried to delete, lock or demote their own account.
    #[error("you cannot delete, lock or demote your own account")]
    OwnAccount,
    /// The change would leave the site without an active administrator.
    #[error("the site must keep at least one active administrator")]
    LastAdministrator,
    /// Someone who is not an administrator tried to give or take the administrator role, or to change an
    /// administrator's account.
    #[error("only an administrator may change administrators")]
    AdministratorOnly,
    /// An administrator tried to set their own password where the current one is not asked.
    #[error("you change your own password on the change password screen")]
    OwnPassword,
    /// An administrator tried to change the email of their own account, where password reset links are sent.
    #[error("another administrator changes the email of your account")]
    OwnEmail,
}

/// Whether `slug` names a built-in role.
pub fn is_built_in_role(slug: &str) -> bool {
    slug == ADMINISTRATOR || slug == VIEW_ALL
}

/// Checks deleting the role `slug`, or changing its slug to `new_slug`.
///
/// # Errors
///
/// [`GuardError::BuiltInRole`] for a built-in role.
pub fn check_role_change(slug: &str, new_slug: Option<&str>) -> Result<(), GuardError> {
    let renamed = new_slug.is_some_and(|new| new != slug);
    if is_built_in_role(slug) && (new_slug.is_none() || renamed) {
        return Err(GuardError::BuiltInRole);
    }
    Ok(())
}

/// The state of an account before and after a change, as far as the guards care.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountChange {
    /// The account is the acting administrator's own.
    pub own: bool,
    /// The account is an active administrator now.
    pub administrator_before: bool,
    /// The account stays an active administrator after the change (false when deleted or locked).
    pub administrator_after: bool,
    /// The account is deleted or locked by the change.
    pub removed: bool,
    /// Active administrators on the site now, this account included.
    pub active_administrators: u64,
}

/// Checks a change to an account (delete, lock, roles).
///
/// # Errors
///
/// [`GuardError::OwnAccount`] when deleting, locking or demoting one's own account;
/// [`GuardError::LastAdministrator`] when the last active administrator would lose the role.
pub fn check_account_change(change: AccountChange) -> Result<(), GuardError> {
    let demoted = change.administrator_before && !change.administrator_after;
    if change.own && (change.removed || demoted) {
        return Err(GuardError::OwnAccount);
    }
    if demoted && change.active_administrators <= 1 {
        return Err(GuardError::LastAdministrator);
    }
    Ok(())
}

/// Checks that only an administrator changes administrators: giving or taking the `administrator` role, or
/// editing, locking or deleting an account that holds it (otherwise a staff member allowed on the role screen
/// could make themselves administrator).
///
/// # Errors
///
/// [`GuardError::AdministratorOnly`] when `actor_is_administrator` is false and the change touches an
/// administrator.
pub fn check_privileged_change(actor_is_administrator: bool, touches_administrator: bool) -> Result<(), GuardError> {
    if touches_administrator && !actor_is_administrator {
        return Err(GuardError::AdministratorOnly);
    }
    Ok(())
}

/// Checks setting a new password on the Administrators screen, which does not ask for the current one; one's own
/// password is changed on the screen that does.
///
/// # Errors
///
/// [`GuardError::OwnPassword`] when `sets_password` on the actor's `own` account.
///
/// AI-DLC: unit rbac · story US-RBAC-management-administrator-only
pub fn check_password_change(own: bool, sets_password: bool) -> Result<(), GuardError> {
    if own && sets_password {
        return Err(GuardError::OwnPassword);
    }
    Ok(())
}

/// Checks changing an account's email on the Administrators screen, which does not ask for the current password: a
/// password reset link goes to that address, so whoever changes it can take the account over.
///
/// # Errors
///
/// [`GuardError::OwnEmail`] when the email of the actor's `own` account is `changed`.
///
/// AI-DLC: unit rbac · story US-RBAC-management-administrator-only
pub fn check_email_change(own: bool, changed: bool) -> Result<(), GuardError> {
    if own && changed {
        return Err(GuardError::OwnEmail);
    }
    Ok(())
}

/// The only role an account keeps when `administrator` or `view.all` is among the `chosen` role ids, as S-Cart PHP's
/// `UserManager::persist` does: administrator wins over view-all, and the account then holds no other role and no
/// direct permission. `None` when neither is chosen (roles and permissions are kept as chosen).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub fn sole_role(chosen: &[i32], administrator: Option<i32>, view_all: Option<i32>) -> Option<i32> {
    [administrator, view_all]
        .into_iter()
        .flatten()
        .find(|id| chosen.contains(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_password_of_another_account_is_set_without_the_current_one() {
        assert_eq!(check_password_change(true, true), Err(GuardError::OwnPassword));
        assert_eq!(check_password_change(true, false), Ok(()));
        assert_eq!(check_password_change(false, true), Ok(()));
    }

    #[test]
    fn only_the_email_of_another_account_is_changed() {
        assert_eq!(check_email_change(true, true), Err(GuardError::OwnEmail));
        assert_eq!(check_email_change(true, false), Ok(()));
        assert_eq!(check_email_change(false, true), Ok(()));
    }

    #[test]
    fn administrator_or_view_all_becomes_the_only_role() {
        assert_eq!(sole_role(&[5, 1, 2], Some(1), Some(2)), Some(1), "administrator wins");
        assert_eq!(sole_role(&[5, 2], Some(1), Some(2)), Some(2));
        assert_eq!(sole_role(&[5, 6], Some(1), Some(2)), None);
        assert_eq!(sole_role(&[], Some(1), Some(2)), None);
        assert_eq!(sole_role(&[2], None, Some(2)), Some(2), "a missing role is skipped");
    }

    const KEEP: AccountChange = AccountChange {
        own: false,
        administrator_before: true,
        administrator_after: true,
        removed: false,
        active_administrators: 1,
    };

    #[test]
    fn built_in_roles_are_neither_deleted_nor_renamed() {
        assert_eq!(check_role_change(ADMINISTRATOR, None), Err(GuardError::BuiltInRole));
        assert_eq!(
            check_role_change(VIEW_ALL, Some("viewer")),
            Err(GuardError::BuiltInRole)
        );
        assert_eq!(check_role_change(ADMINISTRATOR, Some(ADMINISTRATOR)), Ok(()));
        assert_eq!(check_role_change("manager_content", None), Ok(()));
        assert_eq!(check_role_change("manager_content", Some("editor")), Ok(()));
        assert!(is_built_in_role(VIEW_ALL));
        assert!(!is_built_in_role("editor"));
    }

    #[test]
    fn nobody_deletes_or_locks_their_own_account() {
        let own = AccountChange {
            own: true,
            removed: true,
            administrator_after: false,
            active_administrators: 3,
            ..KEEP
        };
        assert_eq!(check_account_change(own), Err(GuardError::OwnAccount));
        let own_demotion = AccountChange {
            own: true,
            administrator_after: false,
            active_administrators: 3,
            ..KEEP
        };
        assert_eq!(check_account_change(own_demotion), Err(GuardError::OwnAccount));
    }

    #[test]
    fn only_an_administrator_changes_administrators() {
        assert_eq!(check_privileged_change(false, true), Err(GuardError::AdministratorOnly));
        assert_eq!(check_privileged_change(true, true), Ok(()));
        assert_eq!(check_privileged_change(false, false), Ok(()));
    }

    #[test]
    fn the_last_active_administrator_keeps_the_role() {
        let demote = AccountChange {
            administrator_after: false,
            ..KEEP
        };
        assert_eq!(check_account_change(demote), Err(GuardError::LastAdministrator));
        let with_another = AccountChange {
            active_administrators: 2,
            ..demote
        };
        assert_eq!(check_account_change(with_another), Ok(()));
        assert_eq!(check_account_change(KEEP), Ok(()));
        let staff = AccountChange {
            administrator_before: false,
            administrator_after: false,
            removed: true,
            ..KEEP
        };
        assert_eq!(check_account_change(staff), Ok(()));
    }
}
