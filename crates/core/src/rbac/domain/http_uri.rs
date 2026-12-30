//! The `http_uri` of an admin permission and how it matches a request (ADR-rbac-single-authorization-decision,
//! decisions 3–4).
//!
//! The stored format is S-Cart PHP's: comma-separated entries `METHOD::pattern`, where `METHOD` is `ANY` or an
//! HTTP method and the pattern is an admin path including the admin prefix (`ANY::gp247_admin/config/*`).
//! Matching follows PHP's `AdminUser::canAccessUrl` (wildcards on every entry), plus PHP's
//! `AdminPermission::passesFor` exact match of `METHOD::<route template>` so permissions written for routes
//! keep working. Every writing method is checked as `POST`, every reading method as `GET`.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-001
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-rbac-single-authorization-decision

use std::fmt;

/// Longest accepted pattern of one entry, in bytes (the column is `text`; this bounds the work per request).
const MAX_PATTERN_LEN: usize = 255;
/// Most entries one permission may hold; matching runs on every admin request.
pub const MAX_ENTRIES: usize = 200;
/// HTTP methods an entry may name besides `ANY`.
const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

/// Whether a request reads or writes, which decides the method it is checked as.
///
/// AI-DLC: unit rbac · story US-RBAC-001
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessMethod {
    /// `GET` / `HEAD`: checked as `GET`.
    Read,
    /// Every other method: checked as `POST`, as S-Cart PHP's action authorization and admin API writes.
    Write,
}

impl AccessMethod {
    /// Classifies an HTTP method (case-insensitive); anything but `GET` and `HEAD` writes.
    pub fn of(method: &str) -> Self {
        if method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD") {
            Self::Read
        } else {
            Self::Write
        }
    }

    /// The method entries are compared with (`GET` or `POST`).
    pub const fn checked_as(self) -> &'static str {
        match self {
            Self::Read => "GET",
            Self::Write => "POST",
        }
    }
}

/// The method part of an entry.
///
/// AI-DLC: unit rbac · story US-RBAC-001
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleMethod {
    /// `ANY`: every method.
    Any,
    /// One HTTP method, upper case.
    Only(String),
}

/// One `METHOD::pattern` entry, pattern without leading or trailing slashes.
///
/// AI-DLC: unit rbac · story US-RBAC-001
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    method: RuleMethod,
    pattern: String,
}

impl Rule {
    /// The entry's method.
    pub const fn method(&self) -> &RuleMethod {
        &self.method
    }

    /// The entry's pattern (`gp247_admin/config/*`).
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// Whether the entry grants `method` on `path`, or on the route `template` when the entry names it exactly.
    fn grants(&self, method: AccessMethod, path: &str, template: Option<&str>) -> bool {
        let method_ok = match &self.method {
            RuleMethod::Any => true,
            RuleMethod::Only(only) => only == method.checked_as(),
        };
        if !method_ok {
            return false;
        }
        matches_pattern(path, &self.pattern)
            || (matches!(self.method, RuleMethod::Only(_))
                && template.is_some_and(|t| t.trim_matches('/') == self.pattern))
    }
}

impl fmt::Display for Rule {
    /// Shows the entry as stored (`ANY::gp247_admin/config/*`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.method {
            RuleMethod::Any => write!(f, "ANY::{}", self.pattern),
            RuleMethod::Only(method) => write!(f, "{method}::{}", self.pattern),
        }
    }
}

/// Why an `http_uri` typed on the Permissions screen was refused.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HttpUriError {
    /// An entry is not `METHOD::pattern`.
    #[error("`{0}` is not METHOD::path")]
    Malformed(String),
    /// The method is neither `ANY` nor a known HTTP method.
    #[error("unknown method `{0}`")]
    UnknownMethod(String),
    /// The pattern is empty, too long or holds a character outside `[A-Za-z0-9_.{}*/-]`.
    #[error("invalid path `{0}`")]
    InvalidPattern(String),
    /// The value holds more entries than one permission may.
    #[error("a permission holds at most {MAX_ENTRIES} entries")]
    TooManyEntries,
    /// The method is known but requests are never checked as it (only as `GET` or `POST`), so the entry would
    /// grant nothing.
    #[error("method `{0}` never grants access")]
    MethodNeverGrants(String),
}

/// The parsed `http_uri` of one permission.
///
/// AI-DLC: unit rbac · story US-RBAC-001
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpUri {
    rules: Vec<Rule>,
}

impl HttpUri {
    /// Parses a stored value leniently, as S-Cart PHP reads it: an entry without `::` or with an unknown method
    /// is skipped (it can only grant nothing), and so is every entry past the 200th. Returns the value and how
    /// many entries were skipped.
    pub fn parse_lenient(raw: &str) -> (Self, usize) {
        let mut skipped = 0;
        let rules = entries(raw)
            .enumerate()
            .filter_map(|(index, entry)| match parse_entry(entry) {
                Ok(_) if index >= MAX_ENTRIES => {
                    skipped += 1;
                    None
                }
                Ok(rule) => Some(rule),
                Err(_) => {
                    skipped += 1;
                    None
                }
            })
            .collect();
        (Self { rules }, skipped)
    }

    /// Parses a value typed by an administrator, refusing the first bad entry.
    ///
    /// # Errors
    ///
    /// Returns [`HttpUriError`] for an entry that is not `METHOD::pattern`, an unknown method, a method no
    /// request is checked as (anything but `ANY`, `GET`, `POST`), a bad pattern or more than 200 entries.
    pub fn parse_strict(raw: &str) -> Result<Self, HttpUriError> {
        let rules = entries(raw)
            .map(|entry| parse_entry(entry).and_then(granting))
            .collect::<Result<Vec<_>, _>>()?;
        if rules.len() > MAX_ENTRIES {
            return Err(HttpUriError::TooManyEntries);
        }
        Ok(Self { rules })
    }

    /// The entries, in stored order.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// Whether no entry grants anything.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Whether some entry grants `method` on the full admin `path` (prefix included), or names the route
    /// `template` exactly.
    pub fn matches(&self, method: AccessMethod, path: &str, template: Option<&str>) -> bool {
        let path = path.trim_matches('/');
        self.rules.iter().any(|rule| rule.grants(method, path, template))
    }

    /// The value to store: entries joined by commas, duplicates dropped, order kept.
    pub fn to_storage(&self) -> String {
        let mut seen: Vec<String> = Vec::with_capacity(self.rules.len());
        for rule in &self.rules {
            let text = rule.to_string();
            if !seen.contains(&text) {
                seen.push(text);
            }
        }
        seen.join(",")
    }
}

/// `rule`, unless its method is one no request is checked as ([`AccessMethod::checked_as`]).
fn granting(rule: Rule) -> Result<Rule, HttpUriError> {
    match &rule.method {
        RuleMethod::Only(method)
            if ![AccessMethod::Read, AccessMethod::Write]
                .iter()
                .any(|checked| checked.checked_as() == method) =>
        {
            Err(HttpUriError::MethodNeverGrants(method.clone()))
        }
        _ => Ok(rule),
    }
}

/// Non-empty, trimmed entries of a stored value.
fn entries(raw: &str) -> impl Iterator<Item = &str> {
    raw.split(',').map(str::trim).filter(|entry| !entry.is_empty())
}

/// Parses one `METHOD::pattern` entry.
fn parse_entry(entry: &str) -> Result<Rule, HttpUriError> {
    let (method, pattern) = entry
        .split_once("::")
        .ok_or_else(|| HttpUriError::Malformed(entry.to_string()))?;
    let method = method.trim().to_ascii_uppercase();
    let method = if method == "ANY" {
        RuleMethod::Any
    } else if METHODS.contains(&method.as_str()) {
        RuleMethod::Only(method)
    } else {
        return Err(HttpUriError::UnknownMethod(method));
    };
    let pattern = pattern.trim().trim_matches('/');
    let valid = !pattern.is_empty()
        && pattern.len() <= MAX_PATTERN_LEN
        && pattern
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '{' | '}' | '*' | '/'));
    if !valid {
        return Err(HttpUriError::InvalidPattern(pattern.to_string()));
    }
    Ok(Rule {
        method,
        pattern: pattern.to_string(),
    })
}

/// S-Cart PHP's `AdminUser::matchUriPattern`: exact, `base/*` (base or below), `prefix*`, `base/{id}` (base or
/// below). Both sides come without leading or trailing slashes.
fn matches_pattern(path: &str, pattern: &str) -> bool {
    if pattern == path {
        return true;
    }
    let base_or_below = |base: &str| {
        let base = base.trim_end_matches('/');
        path == base || path.strip_prefix(base).is_some_and(|rest| rest.starts_with('/'))
    };
    if let Some(base) = pattern.strip_suffix("/*") {
        return base_or_below(base);
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return path.starts_with(prefix);
    }
    if let Some(base) = pattern.strip_suffix("{id}") {
        return base_or_below(base);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(raw: &str) -> HttpUri {
        HttpUri::parse_strict(raw).expect("valid http_uri")
    }

    #[test]
    fn a_permission_holds_at_most_two_hundred_entries() {
        let many = vec!["GET::gp247_admin/a"; 201].join(",");
        assert_eq!(HttpUri::parse_strict(&many), Err(HttpUriError::TooManyEntries));
        let (uri, skipped) = HttpUri::parse_lenient(&many);
        assert_eq!((uri.rules().len(), skipped), (200, 1));
        assert!(HttpUri::parse_strict(&vec!["GET::gp247_admin/a"; 200].join(",")).is_ok());
    }

    #[test]
    fn reading_and_writing_methods_are_checked_as_get_and_post() {
        assert_eq!(AccessMethod::of("get"), AccessMethod::Read);
        assert_eq!(AccessMethod::of("HEAD"), AccessMethod::Read);
        for method in ["POST", "PUT", "patch", "DELETE", "OPTIONS"] {
            assert_eq!(AccessMethod::of(method), AccessMethod::Write, "{method}");
        }
        assert_eq!(AccessMethod::Read.checked_as(), "GET");
        assert_eq!(AccessMethod::Write.checked_as(), "POST");
    }

    #[test]
    fn a_wildcard_entry_grants_its_base_and_everything_below() {
        let any = uri("ANY::gp247_admin/config/*");
        assert!(any.matches(AccessMethod::Read, "/gp247_admin/config/", None));
        assert!(any.matches(AccessMethod::Write, "gp247_admin/config/general", None));
        assert!(!any.matches(AccessMethod::Read, "gp247_admin/configx", None));
        assert!(!any.matches(AccessMethod::Read, "gp247_admin", None));
    }

    #[test]
    fn a_method_entry_grants_only_its_method() {
        let get = uri("GET::gp247_admin/config/*");
        assert!(get.matches(AccessMethod::Read, "gp247_admin/config/general", None));
        assert!(!get.matches(AccessMethod::Write, "gp247_admin/config/general", None));
        let (put, _) = HttpUri::parse_lenient("PUT::gp247_admin/config/*");
        assert!(
            !put.matches(AccessMethod::Write, "gp247_admin/config/general", None),
            "writes are checked as POST"
        );
    }

    #[test]
    fn exact_star_and_id_patterns_follow_s_cart_php() {
        assert!(uri("GET::gp247_admin").matches(AccessMethod::Read, "gp247_admin", None));
        assert!(!uri("GET::gp247_admin").matches(AccessMethod::Read, "gp247_admin/config", None));
        let star = uri("ANY::gp247_admin/order*");
        assert!(star.matches(AccessMethod::Read, "gp247_admin/orders", None));
        assert!(!star.matches(AccessMethod::Read, "gp247_admin/ord", None));
        let id = uri("POST::gp247_admin/order/{id}");
        assert!(id.matches(AccessMethod::Write, "gp247_admin/order", None));
        assert!(id.matches(AccessMethod::Write, "gp247_admin/order/OR-1", None));
        assert!(!id.matches(AccessMethod::Write, "gp247_admin/orders", None));
        assert!(!uri("ANY::gp247_admin/a/b").matches(AccessMethod::Read, "gp247_admin/a/b/c", None));
    }

    #[test]
    fn a_method_entry_naming_the_route_template_grants_that_route() {
        let template = uri("POST::gp247_admin/config/{form}");
        assert!(template.matches(
            AccessMethod::Write,
            "gp247_admin/config/general",
            Some("/gp247_admin/config/{form}")
        ));
        assert!(!template.matches(AccessMethod::Write, "gp247_admin/config/general", None));
        assert!(!template.matches(
            AccessMethod::Read,
            "gp247_admin/config/general",
            Some("/gp247_admin/config/{form}")
        ));
        let any = uri("ANY::gp247_admin/config/{form}");
        assert!(
            !any.matches(
                AccessMethod::Write,
                "gp247_admin/config/general",
                Some("gp247_admin/config/{form}")
            ),
            "ANY entries match the path only, as in S-Cart PHP"
        );
    }

    #[test]
    fn several_entries_grant_their_union() {
        let both = uri(" GET::gp247_admin , ANY::gp247_admin/config/* ,");
        assert_eq!(both.rules().len(), 2);
        assert!(both.matches(AccessMethod::Read, "gp247_admin", None));
        assert!(both.matches(AccessMethod::Write, "gp247_admin/config/x", None));
        assert!(!both.matches(AccessMethod::Write, "gp247_admin", None));
    }

    #[test]
    fn typed_values_are_checked_and_stored_normalized() {
        assert_eq!(
            HttpUri::parse_strict("config"),
            Err(HttpUriError::Malformed("config".into()))
        );
        assert_eq!(
            HttpUri::parse_strict("FETCH::a"),
            Err(HttpUriError::UnknownMethod("FETCH".into()))
        );
        assert_eq!(
            HttpUri::parse_strict("ANY::/"),
            Err(HttpUriError::InvalidPattern(String::new()))
        );
        assert_eq!(
            HttpUri::parse_strict("ANY::a b"),
            Err(HttpUriError::InvalidPattern("a b".into()))
        );
        assert!(HttpUri::parse_strict(&format!("ANY::{}", "a".repeat(256))).is_err());
        for method in ["HEAD", "PUT", "patch", "DELETE", "OPTIONS"] {
            assert_eq!(
                HttpUri::parse_strict(&format!("GET::a,{method}::b")),
                Err(HttpUriError::MethodNeverGrants(method.to_ascii_uppercase())),
                "requests are checked only as GET or POST"
            );
        }
        assert!(HttpUri::parse_strict("ANY::a,GET::b,POST::c").is_ok());
        assert_eq!(
            HttpUri::parse_lenient("PUT::a,GET::b").0.rules().len(),
            2,
            "stored values are still read as they are"
        );
        let value = uri("get::/gp247_admin/,ANY::gp247_admin/x/*,GET::gp247_admin");
        assert_eq!(value.to_storage(), "GET::gp247_admin,ANY::gp247_admin/x/*");
        assert!(uri("").is_empty());
        assert_eq!(value.rules()[0].method(), &RuleMethod::Only("GET".into()));
        assert_eq!(value.rules()[1].pattern(), "gp247_admin/x/*");
    }

    #[test]
    fn stored_values_skip_bad_entries_instead_of_failing() {
        let (value, skipped) = HttpUri::parse_lenient("junk,FETCH::a,ANY::gp247_admin/x");
        assert_eq!(skipped, 2);
        assert_eq!(value.to_storage(), "ANY::gp247_admin/x");
    }
}
