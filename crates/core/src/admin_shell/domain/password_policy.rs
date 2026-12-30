//! Password policy of one account audience (administrators, customers, …): stored as six GLOBAL settings
//! `<audience>_password_{min,max,letter,mixedcase,number,symbol}` and enforced on every path that sets a
//! password of that audience (ADR-admin-shell-admin-authentication, decision 4).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-password-policy-audiences
// @aidlc-story US-admin-shell-password-policy-single-source
// @aidlc-adr ADR-admin-shell-admin-authentication

/// Smallest minimum length an owner may set.
pub const LOWEST_MIN_LENGTH: u16 = 6;
/// Largest maximum length an owner may set, in characters. Bcrypt reads only the first 72 bytes, so the
/// framework's `Password` field also refuses any password over 72 bytes: with accented or non-Latin letters
/// (2–4 bytes each) a password is refused before it reaches 72 characters, never silently cut.
pub const HIGHEST_MAX_LENGTH: u16 = 72;

/// Length bounds and character classes a new password must satisfy.
///
/// Built only through [`PasswordPolicy::new`], [`PasswordPolicy::validate`] or
/// [`PasswordPolicy::from_settings`], so `LOWEST_MIN_LENGTH <= min <= max <= HIGHEST_MAX_LENGTH` always holds.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasswordPolicy {
    min: u16,
    max: u16,
    letters: bool,
    mixed_case: bool,
    numbers: bool,
    symbols: bool,
}

/// The six settings of a policy, in the order the screen shows them.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyField {
    /// Minimum length.
    Min,
    /// Maximum length.
    Max,
    /// At least one letter.
    Letter,
    /// Upper and lower case letters.
    MixedCase,
    /// At least one digit.
    Number,
    /// At least one symbol.
    Symbol,
}

impl PolicyField {
    /// Every field, in screen order.
    pub const ALL: [Self; 6] = [
        Self::Min,
        Self::Max,
        Self::Letter,
        Self::MixedCase,
        Self::Number,
        Self::Symbol,
    ];

    /// Suffix of the setting key and name of the form field (`min`, `mixedcase`, …).
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Min => "min",
            Self::Max => "max",
            Self::Letter => "letter",
            Self::MixedCase => "mixedcase",
            Self::Number => "number",
            Self::Symbol => "symbol",
        }
    }

    /// Key of the setting for `audience`, as in S-Cart PHP: `admin_password_min`.
    pub fn key(self, audience: &str) -> String {
        format!("{audience}_password_{}", self.suffix())
    }

    /// Translation key of the field's label, stored in the `detail` column as S-Cart PHP does.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Min => "admin.password_policy.min",
            Self::Max => "admin.password_policy.max",
            Self::Letter => "admin.password_policy.letter",
            Self::MixedCase => "admin.password_policy.mixed",
            Self::Number => "admin.password_policy.number",
            Self::Symbol => "admin.password_policy.symbol",
        }
    }

    /// `sort` column of the stored row, as seeded by S-Cart PHP (lengths 0, switches 1–4).
    pub const fn sort(self) -> i32 {
        match self {
            Self::Min | Self::Max => 0,
            Self::Letter => 1,
            Self::MixedCase => 2,
            Self::Number => 3,
            Self::Symbol => 4,
        }
    }
}

/// A rule an owner's input broke, on the field to show it next to.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyViolation {
    /// Field the message belongs to.
    pub field: PolicyField,
    /// Broken rule.
    pub rule: PolicyRule,
}

/// Rules of the policy settings themselves.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyRule {
    /// The value is not a whole number.
    NotAnInteger,
    /// The minimum is below [`LOWEST_MIN_LENGTH`].
    BelowLowestMin,
    /// The maximum is above [`HIGHEST_MAX_LENGTH`].
    AboveHighestMax,
    /// The minimum is greater than the maximum.
    MinAboveMax,
}

impl PolicyViolation {
    /// Translation key of the message, as in S-Cart PHP (`admin.password_policy.error_min` takes `:floor`,
    /// `error_max` takes `:ceiling`, `error_range` takes nothing).
    pub const fn message_key(&self) -> &'static str {
        match (self.field, self.rule) {
            (_, PolicyRule::MinAboveMax) => "admin.password_policy.error_range",
            (PolicyField::Max, _) | (_, PolicyRule::AboveHighestMax) => "admin.password_policy.error_max",
            _ => "admin.password_policy.error_min",
        }
    }
}

/// Raw values an owner submitted for one audience; numbers stay text until [`PasswordPolicy::validate`].
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyInput {
    /// Minimum length as typed.
    pub min: String,
    /// Maximum length as typed.
    pub max: String,
    /// Whether a letter is required.
    pub letter: bool,
    /// Whether upper and lower case are required.
    pub mixed_case: bool,
    /// Whether a digit is required.
    pub number: bool,
    /// Whether a symbol is required.
    pub symbol: bool,
}

impl PasswordPolicy {
    /// A policy with lengths only and no character class required.
    ///
    /// # Errors
    ///
    /// Returns the violations of [`PasswordPolicy::validate`] when the bounds are out of range.
    pub fn new(min: u16, max: u16) -> Result<Self, Vec<PolicyViolation>> {
        Self::validate(&PolicyInput {
            min: min.to_string(),
            max: max.to_string(),
            ..PolicyInput::default()
        })
    }

    /// Checks an owner's input before anything is stored: the minimum is a whole number of at least 6, the
    /// maximum a whole number of at most 72, and the minimum does not exceed the maximum.
    ///
    /// # Errors
    ///
    /// Returns every violation, each on the field to show it next to; nothing may be stored then.
    pub fn validate(input: &PolicyInput) -> Result<Self, Vec<PolicyViolation>> {
        let mut violations = Vec::new();
        let mut violate = |field, rule| violations.push(PolicyViolation { field, rule });
        let min = input.min.trim().parse::<u16>();
        let max = input.max.trim().parse::<u16>();
        match min {
            Ok(min) if min < LOWEST_MIN_LENGTH => violate(PolicyField::Min, PolicyRule::BelowLowestMin),
            Ok(_) => {}
            Err(_) => violate(PolicyField::Min, PolicyRule::NotAnInteger),
        }
        match max {
            Ok(max) if max > HIGHEST_MAX_LENGTH => violate(PolicyField::Max, PolicyRule::AboveHighestMax),
            Ok(_) => {}
            Err(_) => violate(PolicyField::Max, PolicyRule::NotAnInteger),
        }
        if let (Ok(min), Ok(max)) = (&min, &max)
            && min > max
        {
            violate(PolicyField::Min, PolicyRule::MinAboveMax);
        }
        match (min, max) {
            (Ok(min), Ok(max)) if violations.is_empty() => Ok(Self {
                min,
                max,
                letters: input.letter,
                mixed_case: input.mixed_case,
                numbers: input.number,
                symbols: input.symbol,
            }),
            _ => Err(violations),
        }
    }

    /// The policy stored for `audience`, read through `setting`. Each missing or invalid value falls back to
    /// its own default, so a damaged row never drops the owner's other choices (a stricter switch stays on)
    /// and never breaks password changes; bounds that contradict each other fall back together.
    pub fn from_settings(audience: &str, defaults: Self, setting: impl Fn(&str) -> Option<String>) -> Self {
        let length = |field: PolicyField, fallback: u16, valid: fn(u16) -> bool| {
            setting(&field.key(audience))
                .and_then(|value| value.trim().parse::<u16>().ok())
                .filter(|value| valid(*value))
                .unwrap_or(fallback)
        };
        let flag = |field: PolicyField, fallback: bool| {
            setting(&field.key(audience)).map_or(fallback, |value| matches!(value.trim(), "1" | "true" | "on"))
        };
        let min = length(PolicyField::Min, defaults.min, |min| min >= LOWEST_MIN_LENGTH);
        let max = length(PolicyField::Max, defaults.max, |max| max <= HIGHEST_MAX_LENGTH);
        let (min, max) = if min <= max {
            (min, max)
        } else {
            (defaults.min, defaults.max)
        };
        Self {
            min,
            max,
            letters: flag(PolicyField::Letter, defaults.letters),
            mixed_case: flag(PolicyField::MixedCase, defaults.mixed_case),
            numbers: flag(PolicyField::Number, defaults.numbers),
            symbols: flag(PolicyField::Symbol, defaults.symbols),
        }
    }

    /// The six `(key, value)` settings to store for `audience` (`"1"` / `"0"` for the switches).
    pub fn to_settings(&self, audience: &str) -> Vec<(String, String)> {
        let flag = |on: bool| if on { "1" } else { "0" }.to_string();
        vec![
            (PolicyField::Min.key(audience), self.min.to_string()),
            (PolicyField::Max.key(audience), self.max.to_string()),
            (PolicyField::Letter.key(audience), flag(self.letters)),
            (PolicyField::MixedCase.key(audience), flag(self.mixed_case)),
            (PolicyField::Number.key(audience), flag(self.numbers)),
            (PolicyField::Symbol.key(audience), flag(self.symbols)),
        ]
    }

    /// Minimum length in characters.
    pub const fn min(&self) -> u16 {
        self.min
    }

    /// Maximum length in characters.
    pub const fn max(&self) -> u16 {
        self.max
    }

    /// Whether a letter is required.
    pub const fn letters(&self) -> bool {
        self.letters
    }

    /// Whether upper and lower case letters are required.
    pub const fn mixed_case(&self) -> bool {
        self.mixed_case
    }

    /// Whether a digit is required.
    pub const fn numbers(&self) -> bool {
        self.numbers
    }

    /// Whether a symbol is required.
    pub const fn symbols(&self) -> bool {
        self.symbols
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn input(min: &str, max: &str) -> PolicyInput {
        PolicyInput {
            min: min.into(),
            max: max.into(),
            ..PolicyInput::default()
        }
    }

    fn rules(result: Result<PasswordPolicy, Vec<PolicyViolation>>) -> Vec<(PolicyField, PolicyRule)> {
        result.unwrap_err().into_iter().map(|v| (v.field, v.rule)).collect()
    }

    #[test]
    fn valid_bounds_and_switches_build_a_policy() {
        let policy = PasswordPolicy::validate(&PolicyInput {
            min: " 12 ".into(),
            max: "64".into(),
            letter: true,
            symbol: true,
            ..PolicyInput::default()
        })
        .unwrap();
        assert_eq!((policy.min(), policy.max()), (12, 64));
        assert!(policy.letters() && policy.symbols() && !policy.mixed_case() && !policy.numbers());
        assert!(PasswordPolicy::validate(&input("6", "6")).is_ok());
        assert!(PasswordPolicy::validate(&input("72", "72")).is_ok());
    }

    #[test]
    fn a_minimum_below_six_is_refused_on_the_minimum() {
        assert_eq!(
            rules(PasswordPolicy::validate(&input("5", "64"))),
            [(PolicyField::Min, PolicyRule::BelowLowestMin)]
        );
    }

    #[test]
    fn a_maximum_above_the_bcrypt_limit_is_refused_on_the_maximum() {
        assert_eq!(
            rules(PasswordPolicy::validate(&input("12", "73"))),
            [(PolicyField::Max, PolicyRule::AboveHighestMax)]
        );
    }

    #[test]
    fn a_minimum_above_the_maximum_is_refused() {
        assert_eq!(
            rules(PasswordPolicy::validate(&input("20", "10"))),
            [(PolicyField::Min, PolicyRule::MinAboveMax)]
        );
    }

    #[test]
    fn non_numbers_are_refused_and_every_violation_is_reported() {
        assert_eq!(
            rules(PasswordPolicy::validate(&input("abc", "12.5"))),
            [
                (PolicyField::Min, PolicyRule::NotAnInteger),
                (PolicyField::Max, PolicyRule::NotAnInteger)
            ]
        );
        assert_eq!(
            rules(PasswordPolicy::validate(&input("-1", "99"))),
            [
                (PolicyField::Min, PolicyRule::NotAnInteger),
                (PolicyField::Max, PolicyRule::AboveHighestMax)
            ]
        );
        let violation = |field, rule| PolicyViolation { field, rule }.message_key();
        assert_eq!(
            violation(PolicyField::Min, PolicyRule::MinAboveMax),
            "admin.password_policy.error_range"
        );
        assert_eq!(
            violation(PolicyField::Min, PolicyRule::NotAnInteger),
            "admin.password_policy.error_min"
        );
        assert_eq!(
            violation(PolicyField::Max, PolicyRule::NotAnInteger),
            "admin.password_policy.error_max"
        );
        assert_eq!(
            violation(PolicyField::Max, PolicyRule::AboveHighestMax),
            "admin.password_policy.error_max"
        );
    }

    #[test]
    fn settings_round_trip_through_the_php_keys() {
        let policy = PasswordPolicy::validate(&PolicyInput {
            min: "10".into(),
            max: "40".into(),
            mixed_case: true,
            number: true,
            ..PolicyInput::default()
        })
        .unwrap();
        let stored: HashMap<String, String> = policy.to_settings("customer").into_iter().collect();
        assert_eq!(stored["customer_password_min"], "10");
        assert_eq!(stored["customer_password_mixedcase"], "1");
        assert_eq!(stored["customer_password_letter"], "0");
        let defaults = PasswordPolicy::new(8, 64).unwrap();
        let read = PasswordPolicy::from_settings("customer", defaults, |key| stored.get(key).cloned());
        assert_eq!(read, policy);
    }

    #[test]
    fn missing_or_damaged_settings_fall_back_to_the_audience_defaults() {
        let defaults = PasswordPolicy::new(12, 64).unwrap();
        assert_eq!(PasswordPolicy::from_settings("admin", defaults, |_| None), defaults);
        let damaged = PasswordPolicy::from_settings("admin", defaults, |key| {
            (key == "admin_password_min").then(|| "3".to_string())
        });
        assert_eq!(damaged, defaults);
        let one_damaged = PasswordPolicy::from_settings("admin", defaults, |key| match key {
            "admin_password_min" => Some("x".into()),
            "admin_password_max" => Some("40".into()),
            "admin_password_symbol" => Some("1".into()),
            _ => None,
        });
        assert_eq!(
            (one_damaged.min(), one_damaged.max()),
            (12, 40),
            "only the damaged bound falls back"
        );
        assert!(one_damaged.symbols(), "the owner's stricter switch stays on");
        let contradicting = PasswordPolicy::from_settings("admin", defaults, |key| match key {
            "admin_password_min" => Some("50".into()),
            "admin_password_max" => Some("20".into()),
            _ => None,
        });
        assert_eq!((contradicting.min(), contradicting.max()), (12, 64));
        let partial = PasswordPolicy::from_settings("admin", defaults, |key| {
            (key == "admin_password_number").then(|| "1".to_string())
        });
        assert!(partial.numbers());
        assert_eq!(partial.min(), 12);
    }

    #[test]
    fn keys_follow_the_audience_and_field() {
        assert_eq!(PolicyField::MixedCase.key("admin"), "admin_password_mixedcase");
        assert_eq!(PolicyField::ALL.len(), 6);
        assert!(PasswordPolicy::new(5, 10).is_err());
    }

    #[test]
    fn stored_rows_carry_the_php_labels_and_order() {
        assert_eq!(PolicyField::MixedCase.label_key(), "admin.password_policy.mixed");
        let sorts: Vec<i32> = PolicyField::ALL.iter().map(|field| field.sort()).collect();
        assert_eq!(sorts, [0, 0, 1, 2, 3, 4]);
        assert!(
            PolicyField::ALL
                .iter()
                .all(|field| field.label_key().starts_with("admin.password_policy."))
        );
    }
}
