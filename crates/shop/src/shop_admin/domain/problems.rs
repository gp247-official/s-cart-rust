//! Refused fields of the catalog forms: every refusal names the field of the submitted payload and the broken
//! rule, so the screen can translate it and the write services stay free of HTTP (ADR-shop-admin-catalog-service-layer).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-adr ADR-shop-admin-catalog-service-layer

/// Why a submitted field was refused.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogRule {
    /// Nothing given where a value is required.
    Required,
    /// Longer than `max` characters.
    TooLong {
        /// Longest value allowed.
        max: usize,
    },
    /// More than `max` entries.
    TooMany {
        /// Most entries allowed.
        max: usize,
    },
    /// The address book holds `max` addresses already.
    BookFull {
        /// Most addresses a customer keeps.
        max: usize,
    },
    /// The stock moved since the form was opened (orders, returns): it is `now`.
    StockMoved {
        /// Stock now.
        now: String,
    },
    /// Another record of the same scope already uses the value.
    Taken,
    /// A chosen record does not exist (or is outside the admin's stores).
    Unknown,
    /// A chosen record belongs to another store.
    OtherStore,
    /// Not a number.
    NotNumber,
    /// Not a whole number while quantities are whole numbers (`product_qty_decimal` = 0).
    NotInteger,
    /// Below the smallest value allowed.
    BelowMinimum {
        /// Smallest value allowed, as written on screen.
        min: String,
    },
    /// Above the largest value the column holds.
    TooLarge,
    /// Not a date `YYYY-MM-DD` (or date-time `YYYY-MM-DD HH:MM[:SS]`).
    NotDate,
    /// The promotion ends before it starts.
    EndsBeforeStart,
    /// Not one of the values offered.
    NotAllowed,
    /// Not an absolute `http(s)` URL.
    NotUrl,
    /// Not a plausible email address.
    NotEmail,
    /// Not a relative path or `http(s)` URL of an image or file.
    NotPath,
    /// A product cannot contain itself.
    SelfReference,
    /// The same product is listed twice.
    Duplicate,
    /// A group product cannot be part of a combo or group.
    GroupChild,
    /// A category cannot sit under itself or one of its descendants.
    CategoryCycle,
    /// Every `-copy-N` value of a duplicate is taken.
    SuffixExhausted,
    /// The product is part of the listed combos or groups and cannot be deleted.
    InUse {
        /// SKUs of the combos or groups holding it.
        holders: Vec<String>,
    },
    /// Only an administrator of the root store may change this.
    RootOnly,
    /// A plugin hook failed while duplicating.
    PluginFailed {
        /// Key the hook was registered with.
        key: String,
    },
    /// A business refusal with its own message (`admin.currency.delete_blocked_base`…), naming a count when
    /// one helps (orders holding a customer, products using a tax).
    Explained {
        /// Translation key of the message.
        key: &'static str,
        /// Number shown as `:count`, if any.
        count: Option<u64>,
    },
    /// A refusal another service already worded in the administrator's language (the password policy, the
    /// address checks).
    Worded {
        /// The message to show.
        message: String,
    },
}

/// A refused field of a catalog form.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogProblem {
    /// Field of the payload (`sku`, `descriptions.vi.name`, `composition.build.2.product_id`…).
    pub field: String,
    /// Rule broken.
    pub rule: CatalogRule,
}

impl CatalogProblem {
    /// A problem of `field`.
    pub fn new(field: impl Into<String>, rule: CatalogRule) -> Self {
        Self {
            field: field.into(),
            rule,
        }
    }
}

/// Collects problems while a form is reviewed.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Default)]
pub struct Problems(Vec<CatalogProblem>);

impl Problems {
    /// An empty collection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `field` broke `rule`.
    pub fn add(&mut self, field: impl Into<String>, rule: CatalogRule) {
        self.0.push(CatalogProblem::new(field, rule));
    }

    /// The value of `result`, or `None` after recording its problem on `field`.
    pub fn take<T>(&mut self, field: impl Into<String>, result: Result<T, CatalogRule>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(rule) => {
                self.add(field, rule);
                None
            }
        }
    }

    /// Whether nothing was refused.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Adds every problem of `other`.
    pub fn extend(&mut self, other: Vec<CatalogProblem>) {
        self.0.extend(other);
    }

    /// The problems, in the order found.
    pub fn into_vec(self) -> Vec<CatalogProblem> {
        self.0
    }
}

/// A required text: trimmed of surrounding whitespace, not empty, at most `max` characters.
///
/// # Errors
///
/// [`CatalogRule::Required`] or [`CatalogRule::TooLong`].
pub fn required_text(raw: &str, max: usize) -> Result<String, CatalogRule> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(CatalogRule::Required);
    }
    optional_text(text, max)
}

/// An optional text, trimmed, at most `max` characters (`""` when nothing was typed).
///
/// # Errors
///
/// [`CatalogRule::TooLong`].
pub fn optional_text(raw: &str, max: usize) -> Result<String, CatalogRule> {
    let text = raw.trim();
    if text.chars().count() > max {
        return Err(CatalogRule::TooLong { max });
    }
    Ok(text.to_string())
}

/// An optional absolute `http(s)` URL of at most `max` characters.
///
/// # Errors
///
/// [`CatalogRule::NotUrl`] or [`CatalogRule::TooLong`].
pub fn optional_url(raw: &str, max: usize) -> Result<String, CatalogRule> {
    let url = optional_text(raw, max)?;
    if url.is_empty() {
        return Ok(url);
    }
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or(CatalogRule::NotUrl)?;
    if rest.is_empty() || rest.starts_with('/') || url.chars().any(char::is_whitespace) {
        return Err(CatalogRule::NotUrl);
    }
    Ok(url)
}

/// An optional email address (one `@`, a dotted domain, no whitespace) of at most `max` characters.
///
/// # Errors
///
/// [`CatalogRule::NotEmail`] or [`CatalogRule::TooLong`].
pub fn optional_email(raw: &str, max: usize) -> Result<String, CatalogRule> {
    let email = optional_text(raw, max)?;
    if email.is_empty() {
        return Ok(email);
    }
    let plausible = email.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !domain.contains('@')
    });
    if !plausible || email.chars().any(char::is_whitespace) {
        return Err(CatalogRule::NotEmail);
    }
    Ok(email)
}

/// An optional image or file location: a relative path (no `..`, no scheme) or an absolute `http(s)` URL, at most
/// `max` characters (ADR-shop-admin-catalog-interim-inputs decision 1).
///
/// # Errors
///
/// [`CatalogRule::NotPath`] or [`CatalogRule::TooLong`].
pub fn optional_path(raw: &str, max: usize) -> Result<String, CatalogRule> {
    let path = optional_text(raw, max)?;
    if path.is_empty() {
        return Ok(path);
    }
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return optional_url(&path, max).map_err(|_| CatalogRule::NotPath);
    }
    let has_scheme = path.split('/').next().is_some_and(|head| head.contains(':'));
    let escapes = path.split(['/', '\\']).any(|part| part == "..");
    if has_scheme || escapes || path.starts_with("//") || path.contains('\\') || path.chars().any(char::is_control) {
        return Err(CatalogRule::NotPath);
    }
    Ok(path)
}

/// A switch posted as `"1"`/`"0"`, `true`/`false` or nothing: on is `1`, anything else `0`.
pub fn flag(raw: &str) -> i16 {
    i16::from(matches!(raw.trim(), "1" | "true" | "on"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_trimmed_and_bounded() {
        assert_eq!(required_text("  Áo  ", 10).unwrap(), "Áo");
        assert_eq!(required_text("   ", 10), Err(CatalogRule::Required));
        assert_eq!(optional_text("abcdef", 5), Err(CatalogRule::TooLong { max: 5 }));
        assert_eq!(optional_text("", 5).unwrap(), "");
    }

    #[test]
    fn only_absolute_http_urls_are_links() {
        assert!(optional_url("https://gp247.net/a", 100).is_ok());
        assert_eq!(optional_url("", 100).unwrap(), "");
        for bad in ["javascript:alert(1)", "ftp://x", "https://", "https:///x", "http://a b"] {
            assert_eq!(optional_url(bad, 100), Err(CatalogRule::NotUrl), "{bad}");
        }
    }

    #[test]
    fn emails_need_a_local_part_and_a_dotted_domain() {
        assert!(optional_email("sales@gp247.net", 150).is_ok());
        for bad in ["a@b", "@b.c", "a b@c.d", "a@.c", "a@b.c."] {
            assert_eq!(optional_email(bad, 150), Err(CatalogRule::NotEmail), "{bad}");
        }
    }

    #[test]
    fn image_locations_are_relative_paths_or_web_urls() {
        for good in ["/data/product/a.jpg", "data/a.png", "https://cdn.example.com/a.jpg", ""] {
            assert!(optional_path(good, 255).is_ok(), "{good}");
        }
        for bad in [
            "javascript:alert(1)",
            "data:image/png;base64,AA",
            "../etc/passwd",
            "a/../../b",
            "//evil.com/a",
            "a\\b",
            "c:/x",
        ] {
            assert_eq!(optional_path(bad, 255), Err(CatalogRule::NotPath), "{bad}");
        }
    }

    #[test]
    fn switches_read_one_and_true_as_on() {
        assert_eq!(flag("1"), 1);
        assert_eq!(flag("true"), 1);
        assert_eq!(flag("0"), 0);
        assert_eq!(flag(""), 0);
    }

    #[test]
    fn problems_collect_in_order() {
        let mut problems = Problems::new();
        assert!(problems.is_empty());
        assert_eq!(problems.take("a", Ok::<_, CatalogRule>(1)), Some(1));
        assert_eq!(problems.take::<i32>("b", Err(CatalogRule::Required)), None);
        problems.extend(vec![CatalogProblem::new("c", CatalogRule::Taken)]);
        let all = problems.into_vec();
        assert_eq!(all.iter().map(|p| p.field.as_str()).collect::<Vec<_>>(), ["b", "c"]);
    }
}
