//! Values of a template's options as the store owner sets them (ADR-front-admin-theme-options-storage): each kind
//! of option accepts its own shape of value, and the value is stored under a key that cannot meet the extension
//! manager's own keys (`<Key>_installed_version`, `<Key>_<param>`).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-template-customize-entry
// @aidlc-adr ADR-front-admin-theme-options-storage

use super::problems::FieldRule;

/// Configuration group of the stored values.
pub const OPTION_GROUP: &str = "template_option";
/// Longest text value.
pub const TEXT_MAX: usize = 1000;

/// Kind of an option, as the manifest declares it.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// Free text.
    Text,
    /// `#rrggbb`.
    Color,
    /// One of the choices.
    Select,
    /// `1` or `0`.
    Boolean,
    /// A finite number.
    Number,
}

/// Configuration key of option `option` of template `config_key`.
pub fn storage_key(config_key: &str, option: &str) -> String {
    format!("{config_key}__{option}")
}

/// The value to store for `raw`; `None` when the field was left empty (back to the template default).
///
/// # Errors
///
/// [`FieldRule::NotAllowed`] for a value of the wrong shape, [`FieldRule::TooLong`] for a long text.
pub fn checked_value(kind: ValueKind, choices: &[String], raw: &str) -> Result<Option<String>, FieldRule> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let ok = match kind {
        ValueKind::Text => {
            if raw.chars().count() > TEXT_MAX {
                return Err(FieldRule::TooLong { max: TEXT_MAX });
            }
            !raw.chars().any(char::is_control)
        }
        ValueKind::Color => raw.len() == 7 && raw.starts_with('#') && raw[1..].chars().all(|c| c.is_ascii_hexdigit()),
        ValueKind::Select => choices.iter().any(|choice| choice == raw),
        ValueKind::Boolean => matches!(raw, "0" | "1"),
        ValueKind::Number => raw.len() <= 30 && raw.parse::<f64>().is_ok_and(f64::is_finite),
    };
    if ok {
        Ok(Some(if kind == ValueKind::Color {
            raw.to_ascii_lowercase()
        } else {
            raw.to_string()
        }))
    } else {
        Err(FieldRule::NotAllowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_accepts_its_own_shape() {
        let choices = vec!["wide".to_string(), "boxed".to_string()];
        assert_eq!(
            checked_value(ValueKind::Color, &[], "#2563EB"),
            Ok(Some("#2563eb".into()))
        );
        assert_eq!(checked_value(ValueKind::Color, &[], "red"), Err(FieldRule::NotAllowed));
        assert_eq!(
            checked_value(ValueKind::Color, &[], "#12345g"),
            Err(FieldRule::NotAllowed)
        );
        assert_eq!(
            checked_value(ValueKind::Select, &choices, "boxed"),
            Ok(Some("boxed".into()))
        );
        assert_eq!(
            checked_value(ValueKind::Select, &choices, "full"),
            Err(FieldRule::NotAllowed)
        );
        assert_eq!(checked_value(ValueKind::Boolean, &[], "1"), Ok(Some("1".into())));
        assert_eq!(
            checked_value(ValueKind::Boolean, &[], "yes"),
            Err(FieldRule::NotAllowed)
        );
        assert_eq!(checked_value(ValueKind::Number, &[], "12.5"), Ok(Some("12.5".into())));
        for bad in ["NaN", "inf", "1e999", "x"] {
            assert_eq!(
                checked_value(ValueKind::Number, &[], bad),
                Err(FieldRule::NotAllowed),
                "{bad}"
            );
        }
        assert_eq!(
            checked_value(ValueKind::Text, &[], "a\u{0}b"),
            Err(FieldRule::NotAllowed)
        );
        assert_eq!(
            checked_value(ValueKind::Text, &[], &"x".repeat(1001)),
            Err(FieldRule::TooLong { max: TEXT_MAX })
        );
        assert_eq!(checked_value(ValueKind::Text, &[], "  "), Ok(None));
    }

    #[test]
    fn keys_never_meet_the_extension_manager_keys() {
        assert_eq!(storage_key("Mini", "installed_version"), "Mini__installed_version");
    }
}
