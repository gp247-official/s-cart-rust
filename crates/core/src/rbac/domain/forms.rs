//! Field rules of the role, permission and administrator forms (US-RBAC-003): names are plain text within the
//! column width, slugs are lower-case `a-z 0-9 . _ -`, and every refusal names the field and the broken rule so
//! the screen can translate it. No I/O: uniqueness and guards are checked by the services.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker

use super::guard::GuardError;
use super::http_uri::{HttpUri, HttpUriError};

/// Widest role name and slug (`gp247_admin_role.name`, `.slug`).
pub const ROLE_NAME_MAX: usize = 50;
/// Widest permission name (`gp247_admin_permission.name`).
pub const PERMISSION_NAME_MAX: usize = 100;
/// Widest slug of roles and permissions.
pub const SLUG_MAX: usize = 50;
/// Widest administrator display name (`gp247_admin_user.name`).
pub const USER_NAME_MAX: usize = 100;

/// Why a submitted field was refused.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormRule {
    /// Nothing typed where a value is required.
    Empty,
    /// Longer than `max` characters.
    TooLong {
        /// Longest value allowed.
        max: usize,
    },
    /// Not lower-case letters, digits, `.`, `_` or `-`.
    BadSlug,
    /// Another record already uses the value.
    Taken,
    /// An `http_uri` entry is not `METHOD::path`, or names an unknown method or an invalid path.
    BadHttpUri {
        /// The refused entry, as typed.
        entry: String,
    },
    /// An `http_uri` entry names a method no request is checked as, so it would grant nothing.
    MethodNeverGrants {
        /// The refused entry, as typed.
        entry: String,
    },
    /// More `http_uri` entries than a permission may hold.
    TooManyEntries,
    /// A selected record (role, permission, administrator) does not exist.
    Unknown,
    /// Not a valid login name.
    BadUsername,
    /// Not a plausible email address.
    BadEmail,
    /// A message of the administrators' password policy.
    Password(String),
    /// A guard refused the change.
    Guard(GuardError),
}

/// A refused field of a form.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormProblem {
    /// Name of the form field.
    pub field: &'static str,
    /// Rule broken.
    pub rule: FormRule,
}

impl FormProblem {
    /// A problem of `field`.
    pub const fn new(field: &'static str, rule: FormRule) -> Self {
        Self { field, rule }
    }
}

/// A display name, trimmed, required and at most `max` characters.
///
/// # Errors
///
/// [`FormRule::Empty`] or [`FormRule::TooLong`].
pub fn review_name(raw: &str, max: usize) -> Result<String, FormRule> {
    let name: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
    if name.is_empty() {
        return Err(FormRule::Empty);
    }
    if name.chars().count() > max {
        return Err(FormRule::TooLong { max });
    }
    Ok(name)
}

/// A slug, trimmed and lower-cased: 1–50 characters of `a-z 0-9 . _ -`.
///
/// # Errors
///
/// [`FormRule::Empty`], [`FormRule::TooLong`] or [`FormRule::BadSlug`].
pub fn review_slug(raw: &str) -> Result<String, FormRule> {
    let slug = raw.trim().to_lowercase();
    if slug.is_empty() {
        return Err(FormRule::Empty);
    }
    if slug.chars().count() > SLUG_MAX {
        return Err(FormRule::TooLong { max: SLUG_MAX });
    }
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-');
    if !slug.chars().all(allowed) {
        return Err(FormRule::BadSlug);
    }
    Ok(slug)
}

/// The `http_uri` of a permission from the selected and typed entries, normalised for storage (`GET::a,POST::b`).
/// An empty list is allowed (a permission granting nothing yet).
///
/// # Errors
///
/// [`FormRule::BadHttpUri`] or [`FormRule::MethodNeverGrants`] naming the first refused entry, or
/// [`FormRule::TooManyEntries`].
pub fn review_http_uri(entries: &[String]) -> Result<String, FormRule> {
    let joined = entries.iter().map(|entry| entry.trim()).collect::<Vec<_>>().join(",");
    match HttpUri::parse_strict(&joined) {
        Ok(uri) => Ok(uri.to_storage()),
        Err(HttpUriError::TooManyEntries) => Err(FormRule::TooManyEntries),
        Err(_) => {
            let refused = entries
                .iter()
                .map(|entry| entry.trim())
                .filter(|entry| !entry.is_empty())
                .find_map(|entry| {
                    HttpUri::parse_strict(entry)
                        .err()
                        .map(|error| (entry.to_string(), error))
                });
            Err(match refused {
                Some((entry, HttpUriError::MethodNeverGrants(_))) => FormRule::MethodNeverGrants { entry },
                Some((entry, _)) => FormRule::BadHttpUri { entry },
                None => FormRule::BadHttpUri { entry: String::new() },
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_required_and_bounded() {
        assert_eq!(
            review_name("  Content Manager ", ROLE_NAME_MAX),
            Ok("Content Manager".into())
        );
        assert_eq!(review_name("   ", ROLE_NAME_MAX), Err(FormRule::Empty));
        assert_eq!(
            review_name(&"x".repeat(51), ROLE_NAME_MAX),
            Err(FormRule::TooLong { max: 50 })
        );
        assert_eq!(review_name("a\u{0007}b", ROLE_NAME_MAX), Ok("ab".into()));
    }

    #[test]
    fn slugs_are_lower_case_letters_digits_and_dots() {
        assert_eq!(review_slug(" Manager_Content "), Ok("manager_content".into()));
        assert_eq!(review_slug("view.all"), Ok("view.all".into()));
        assert_eq!(review_slug(""), Err(FormRule::Empty));
        assert_eq!(review_slug("a b"), Err(FormRule::BadSlug));
        assert_eq!(review_slug("rôle"), Err(FormRule::BadSlug));
        assert_eq!(review_slug(&"a".repeat(51)), Err(FormRule::TooLong { max: 50 }));
    }

    #[test]
    fn http_uri_entries_are_checked_and_normalised() {
        let entries = vec![
            "get::gp247_admin/role".to_string(),
            " ANY::gp247_admin/role/* ".into(),
            String::new(),
        ];
        assert_eq!(
            review_http_uri(&entries),
            Ok("GET::gp247_admin/role,ANY::gp247_admin/role/*".into())
        );
        assert_eq!(review_http_uri(&[]), Ok(String::new()));
        assert_eq!(
            review_http_uri(&["GET::ok".into(), "nonsense".into()]),
            Err(FormRule::BadHttpUri {
                entry: "nonsense".into()
            })
        );
        assert_eq!(
            review_http_uri(&["GET::ok".into(), " DELETE::gone ".into()]),
            Err(FormRule::MethodNeverGrants {
                entry: "DELETE::gone".into()
            })
        );
        let many: Vec<String> = (0..201).map(|n| format!("GET::p{n}")).collect();
        assert_eq!(review_http_uri(&many), Err(FormRule::TooManyEntries));
    }
}
