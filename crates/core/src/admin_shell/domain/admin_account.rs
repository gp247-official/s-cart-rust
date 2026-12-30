//! Shape of an administrator's login name and email, as S-Cart PHP checks them when an account is created.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-adr ADR-admin-shell-admin-authentication

/// Shortest login name (S-Cart PHP `min:3`).
pub const USERNAME_MIN: usize = 3;
/// Longest login name (column `varchar(100)`).
pub const USERNAME_MAX: usize = 100;
/// Longest email (column `varchar(150)`).
pub const EMAIL_MAX: usize = 150;

/// Whether `username` is 3–100 characters of ASCII letters, digits, `@`, `.` or `_`
/// (S-Cart PHP `regex:/(^([0-9A-Za-z@\._]+)$)/`).
///
/// AI-DLC: unit admin-shell · story US-AUI-007
pub fn is_valid_username(username: &str) -> bool {
    (USERNAME_MIN..=USERNAME_MAX).contains(&username.len())
        && username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '_'))
}

/// Whether `email` looks like one address: one `@` with text on both sides, a dot in the domain, no
/// whitespace, at most 150 bytes. Delivery is the real check; this only catches typos.
pub fn is_plausible_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    email.len() <= EMAIL_MAX
        && !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !email.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_follow_the_php_pattern() {
        for good in ["admin", "ops.team_1", "a@b"] {
            assert!(is_valid_username(good), "{good}");
        }
        let too_long = "a".repeat(101);
        for bad in ["ab", "with space", "name-dash", "tên", too_long.as_str(), ""] {
            assert!(!is_valid_username(bad), "{bad}");
        }
    }

    #[test]
    fn emails_need_one_at_and_a_dotted_domain() {
        assert!(is_plausible_email("owner@example.com"));
        let too_long = format!("{}@example.com", "a".repeat(150));
        for bad in [
            "owner",
            "@example.com",
            "owner@example",
            "a@b@c.com",
            "o wner@example.com",
            "owner@.com",
            too_long.as_str(),
        ] {
            assert!(!is_plausible_email(bad), "{bad}");
        }
    }
}
