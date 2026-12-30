//! Refused fields of the front CMS screens and the field rules they share (S-Cart PHP Livewire rules of the
//! Banner, BannerType, Link, LinkGroup, Page and LayoutBlock forms, limits cut to the database columns —
//! Logical Design §9.1, deviation #3).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-002
// @aidlc-story US-FADM-003
// @aidlc-story US-FADM-004

/// `raw` as plain text is stored (`gp247_text_plain`, the same rule as the core admin shell, which a domain layer
/// may not import): control characters dropped except tab and line breaks, white space and BOM trimmed at both
/// ends, markup kept.
pub fn plain_text(raw: &str) -> String {
    let kept: String = raw
        .chars()
        .filter(|c| matches!(c, '\t' | '\n' | '\r') || !c.is_control())
        .collect();
    kept.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .to_string()
}

/// Why a field was refused.
///
/// AI-DLC: unit front-admin · story US-FADM-001
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldRule {
    /// Empty where a value is needed.
    Required,
    /// More than `max` characters.
    TooLong {
        /// Limit in characters.
        max: usize,
    },
    /// Not a whole number of at least 0.
    NotSortOrder,
    /// Not one of the offered choices.
    NotAllowed,
    /// Already used by another record.
    Taken,
    /// A record of another store, or none.
    OtherStore,
    /// Not a path in the media tree.
    NotMediaPath,
    /// A file of another store's folder.
    OtherStoreFile,
    /// Not an absolute `http` / `https` URL (canonical URL of the SEO panel).
    NotWebUrl,
    /// Raw HTML, which only administrators may write.
    AdministratorsOnly,
    /// Raw HTML an administrator sent without their own password.
    OwnPasswordNeeded,
    /// Not the administrator's own password.
    OwnPasswordWrong,
}

/// A refused field.
///
/// AI-DLC: unit front-admin · story US-FADM-001
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldProblem {
    /// Field name as the form posts it (`name`, `descriptions.vi.name`).
    pub field: String,
    /// Rule broken.
    pub rule: FieldRule,
}

/// Refused fields collected while checking a form.
///
/// AI-DLC: unit front-admin · story US-FADM-001
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Problems(Vec<FieldProblem>);

impl Problems {
    /// No problem yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `field` broke `rule`.
    pub fn add(&mut self, field: impl Into<String>, rule: FieldRule) {
        self.0.push(FieldProblem {
            field: field.into(),
            rule,
        });
    }

    /// The value of `result`, or `None` after recording its problem on `field`.
    pub fn take<T>(&mut self, field: impl Into<String>, result: Result<T, FieldRule>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(rule) => {
                self.add(field, rule);
                None
            }
        }
    }

    /// Whether every field passed.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The problems, in the order found.
    pub fn into_vec(self) -> Vec<FieldProblem> {
        self.0
    }
}

/// Outcome of a write: the value, or every refused field (nothing was written).
pub type Checked<T> = Result<T, Vec<FieldProblem>>;

/// A required text stored as typed (`gp247_text_plain`): control characters and outer spaces dropped, not empty,
/// at most `max` characters.
///
/// # Errors
///
/// [`FieldRule::Required`] or [`FieldRule::TooLong`].
pub fn required_text(raw: &str, max: usize) -> Result<String, FieldRule> {
    let text = optional_text(raw, max)?;
    if text.is_empty() {
        return Err(FieldRule::Required);
    }
    Ok(text)
}

/// An optional text stored as typed, at most `max` characters (`""` when nothing was typed).
///
/// # Errors
///
/// [`FieldRule::TooLong`].
pub fn optional_text(raw: &str, max: usize) -> Result<String, FieldRule> {
    let text = plain_text(raw);
    if text.chars().count() > max {
        return Err(FieldRule::TooLong { max });
    }
    Ok(text)
}

/// Markup typed by a trusted administrator (banner HTML, page content), kept byte for byte except invalid
/// control characters, as PHP keeps its rich-text fields raw.
pub fn html(raw: &str) -> String {
    raw.chars()
        .filter(|c| matches!(c, '\t' | '\n' | '\r') || !c.is_control())
        .collect()
}

/// An optional link (`url` of a banner or menu link): any address, path or route name as in PHP, except a
/// script or data scheme that would run in the visitor's browser.
///
/// # Errors
///
/// [`FieldRule::TooLong`] or [`FieldRule::NotAllowed`].
pub fn optional_link(raw: &str, max: usize) -> Result<String, FieldRule> {
    let link = optional_text(raw, max)?;
    let scheme: String = link
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .take(16)
        .collect::<String>()
        .to_ascii_lowercase();
    if ["javascript:", "vbscript:", "data:"]
        .iter()
        .any(|bad| scheme.starts_with(bad))
    {
        return Err(FieldRule::NotAllowed);
    }
    Ok(link)
}

/// A required link (see [`optional_link`]).
///
/// # Errors
///
/// [`FieldRule::Required`], [`FieldRule::TooLong`] or [`FieldRule::NotAllowed`].
pub fn required_link(raw: &str, max: usize) -> Result<String, FieldRule> {
    let link = optional_link(raw, max)?;
    if link.is_empty() {
        return Err(FieldRule::Required);
    }
    Ok(link)
}

/// A sort position: a whole number from 0 (PHP `required|numeric|min:0` on an `int` column).
///
/// # Errors
///
/// [`FieldRule::Required`] when empty; [`FieldRule::NotSortOrder`] otherwise.
pub fn sort_order(raw: &str) -> Result<i32, FieldRule> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(FieldRule::Required);
    }
    raw.parse::<i32>()
        .ok()
        .filter(|value| *value >= 0)
        .ok_or(FieldRule::NotSortOrder)
}

/// A switch posted as `"1"`/`"0"`, `true`/`false` or nothing: on is `1`.
pub fn flag(raw: &str) -> i16 {
    i16::from(matches!(raw.trim(), "1" | "true" | "on"))
}

/// `raw` when it is one of `allowed`.
///
/// # Errors
///
/// [`FieldRule::Required`] when empty, [`FieldRule::NotAllowed`] otherwise.
pub fn one_of<'a>(raw: &str, allowed: &[&'a str]) -> Result<&'a str, FieldRule> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(FieldRule::Required);
    }
    allowed
        .iter()
        .find(|choice| **choice == raw)
        .copied()
        .ok_or(FieldRule::NotAllowed)
}

/// Link targets offered by the Banner and Link forms.
pub const TARGETS: [&str; 2] = ["_self", "_blank"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_stored_as_typed_and_bounded() {
        assert_eq!(required_text("  <b>Sale</b> ", 20).unwrap(), "<b>Sale</b>");
        assert_eq!(required_text(" \u{0} ", 10), Err(FieldRule::Required));
        assert_eq!(optional_text("abcd", 3), Err(FieldRule::TooLong { max: 3 }));
        assert_eq!(optional_text("", 3).unwrap(), "");
        assert_eq!(required_text("Tiếng", 5).unwrap(), "Tiếng");
    }

    #[test]
    fn html_keeps_markup_and_drops_control_characters() {
        assert_eq!(html(" <p>a\u{0}b</p>\n"), " <p>ab</p>\n");
    }

    #[test]
    fn sort_positions_are_whole_numbers_from_zero() {
        assert_eq!(sort_order(" 3 "), Ok(3));
        assert_eq!(sort_order("0"), Ok(0));
        assert_eq!(sort_order(""), Err(FieldRule::Required));
        for bad in ["-1", "1.5", "x", "99999999999"] {
            assert_eq!(sort_order(bad), Err(FieldRule::NotSortOrder), "{bad}");
        }
    }

    #[test]
    fn links_refuse_script_and_data_schemes() {
        assert_eq!(optional_link("/sale", 100).unwrap(), "/sale");
        assert_eq!(
            optional_link("https://shop.example", 100).unwrap(),
            "https://shop.example"
        );
        assert_eq!(optional_link("route_front::home", 100).unwrap(), "route_front::home");
        for bad in [
            "javascript:alert(1)",
            " JavaScript:x",
            "java	script:x",
            "vbscript:x",
            "data:text/html,x",
        ] {
            assert_eq!(optional_link(bad, 100), Err(FieldRule::NotAllowed), "{bad}");
        }
        assert_eq!(required_link(" ", 10), Err(FieldRule::Required));
    }

    #[test]
    fn switches_and_choices() {
        assert_eq!((flag("1"), flag("true"), flag("0"), flag("")), (1, 1, 0, 0));
        assert_eq!(one_of("_blank", &TARGETS), Ok("_blank"));
        assert_eq!(one_of("", &TARGETS), Err(FieldRule::Required));
        assert_eq!(one_of("_top", &TARGETS), Err(FieldRule::NotAllowed));
    }

    #[test]
    fn problems_are_collected_per_field() {
        let mut problems = Problems::new();
        assert_eq!(problems.take("a", Ok::<_, FieldRule>(1)), Some(1));
        assert_eq!(problems.take::<i32>("b", Err(FieldRule::Required)), None);
        assert!(!problems.is_empty());
        assert_eq!(problems.into_vec()[0].field, "b");
    }
}
