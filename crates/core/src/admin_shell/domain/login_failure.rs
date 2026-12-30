//! A failed sign-in as it is recorded (S-Cart PHP `LoginFailureRecorder`, `LoginFailureSettings`): never the password,
//! texts cleaned and cut to their columns, and which groups of accounts are recorded.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-login-failure-log
// @aidlc-story US-admin-shell-login-failure-list
// @aidlc-adr ADR-admin-shell-operation-log-middleware

use std::collections::BTreeSet;

use super::operation_log::clean_text;

/// Setting (all stores) holding the recorded groups, separated by commas.
pub const AUDIENCES_KEY: &str = "login_failure_audiences";
/// Groups recorded until the setting is saved.
pub const DEFAULT_AUDIENCES: &str = "admin";
/// Rows a group may write at once and, after such a burst, per minute, whatever the number of attempts.
pub const MAX_ROWS_PER_MINUTE: u32 = 300;
/// Days rows are kept unless the site says otherwise.
pub const DEFAULT_KEEP_DAYS: u32 = 30;
/// Fewest days rows are kept: the alert looks at the last 24 hours.
pub const MIN_KEEP_DAYS: u32 = 1;
/// Width of the `identity` column.
const MAX_IDENTITY: usize = 191;
/// Width of the `user_agent` column.
const MAX_USER_AGENT: usize = 255;
/// Width of the `ip` column.
const MAX_IP: usize = 45;
/// Width of the `account_id` column.
const MAX_ACCOUNT: usize = 64;

/// Why a sign-in failed.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-log
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    /// The name and password sign nobody in.
    InvalidCredentials,
    /// Too many attempts: the password was not even checked.
    Throttled,
}

impl FailureReason {
    /// The word stored in the row.
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidCredentials => "invalid_credentials",
            Self::Throttled => "throttled",
        }
    }
}

/// Who tried to sign in, and from where. There is no place for the password.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-log
#[derive(Debug, Clone, Copy)]
pub struct Attempt<'a> {
    /// Group of accounts (`admin`, `customer`).
    pub audience: &'a str,
    /// Name or e-mail address as typed.
    pub identity: &'a str,
    /// Account of that name, when there is one.
    pub account_id: Option<&'a str>,
    /// Address of the client.
    pub ip: &'a str,
    /// Browser or application of the client.
    pub user_agent: &'a str,
}

/// The columns of a row, cleaned and cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureRow {
    /// Name as typed; `None` when blank.
    pub identity: Option<String>,
    /// Account of that name.
    pub account_id: Option<String>,
    /// Address of the client.
    pub ip: Option<String>,
    /// Browser or application of the client.
    pub user_agent: Option<String>,
}

impl From<&Attempt<'_>> for FailureRow {
    /// Cleans every text: a control character or an endless name must not hide an attempt.
    fn from(attempt: &Attempt<'_>) -> Self {
        let text = |text: &str, max| Some(clean_text(text, max)).filter(|text| !text.is_empty());
        Self {
            identity: text(attempt.identity, MAX_IDENTITY),
            account_id: attempt.account_id.and_then(|id| text(id, MAX_ACCOUNT)),
            ip: text(attempt.ip, MAX_IP),
            user_agent: text(attempt.user_agent, MAX_USER_AGENT),
        }
    }
}

/// The groups named by the setting `raw` that exist among `known`; the default when nothing was ever saved.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-list
pub fn recorded_audiences<'a>(raw: Option<&str>, known: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    let known: BTreeSet<&str> = known.into_iter().collect();
    raw.unwrap_or(DEFAULT_AUDIENCES)
        .split(',')
        .map(str::trim)
        .filter(|audience| known.contains(audience))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cleaned_and_cut_to_their_columns() {
        let long = "x".repeat(400);
        let row = FailureRow::from(&Attempt {
            audience: "admin",
            identity: &format!("ad\u{0}min\n{long}"),
            account_id: Some(&long),
            ip: &long,
            user_agent: &long,
        });
        let identity = row.identity.unwrap();
        assert!(identity.starts_with("adminx") && identity.len() == 191);
        assert_eq!(row.account_id.unwrap().len(), 64);
        assert_eq!(row.ip.unwrap().len(), 45);
        assert_eq!(row.user_agent.unwrap().len(), 255);
    }

    #[test]
    fn blank_texts_are_stored_as_nothing() {
        let row = FailureRow::from(&Attempt {
            audience: "admin",
            identity: "\u{0}",
            account_id: None,
            ip: "",
            user_agent: "",
        });
        assert_eq!(
            (row.identity, row.account_id, row.ip, row.user_agent),
            (None, None, None, None)
        );
    }

    #[test]
    fn only_known_groups_are_recorded_and_administrators_by_default() {
        let known = ["admin", "customer"];
        let recorded = |raw| recorded_audiences(raw, known).into_iter().collect::<Vec<_>>();
        assert_eq!(recorded(None), ["admin"]);
        assert_eq!(recorded(Some(" customer, admin,vendor")), ["admin", "customer"]);
        assert!(recorded(Some("")).is_empty(), "a site may record nobody");
    }
}
