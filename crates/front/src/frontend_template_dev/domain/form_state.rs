//! What a storefront form shows again after the server refused it: the messages of each field and what was typed.
//! Passwords are never kept (ADR-storefront-checkout-draft-and-steps decision 5).
// @aidlc-unit storefront
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Longest typed value kept for a field, in characters.
const OLD_MAX: usize = 2_000;
/// Longest field name kept, in bytes.
const NAME_MAX: usize = 100;
/// Most text kept for a form, in bytes: the form waits in the session, which anybody can fill.
const FORM_MAX: usize = 32_000;

/// Field messages and typed values of a refused form (`form` of the data map).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormState {
    /// Field => its messages.
    pub errors: BTreeMap<String, Vec<String>>,
    /// Field => what was typed.
    pub old: BTreeMap<String, String>,
}

impl std::fmt::Debug for FormState {
    /// Names the refused fields only: what was typed is personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FormState")
            .field("errors", &self.errors.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// Whether `field` holds a secret that must not be kept.
fn is_secret(field: &str) -> bool {
    let name = field.to_ascii_lowercase();
    name.contains("password") || name.contains("captcha") || name.contains("token")
}

impl FormState {
    /// A form with what was typed, without its secrets. What is too long to be a real answer is dropped, and so is a name
    /// ending in `_html`: templates print such variables unescaped.
    pub fn typed(fields: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut room = FORM_MAX;
        let mut old = BTreeMap::new();
        for (field, value) in fields {
            if is_secret(&field) || field.len() > NAME_MAX || field.ends_with("_html") {
                continue;
            }
            let value: String = value.chars().take(OLD_MAX).collect();
            let size = field.len() + value.len();
            if size <= room {
                room -= size;
                old.insert(field, value);
            }
        }
        Self {
            errors: BTreeMap::new(),
            old,
        }
    }

    /// Adds `message` to `field`.
    pub fn refuse(&mut self, field: impl Into<String>, message: impl Into<String>) -> &mut Self {
        self.errors.entry(field.into()).or_default().push(message.into());
        self
    }

    /// Whether no field was refused.
    pub fn is_accepted(&self) -> bool {
        self.errors.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_typed_is_kept_except_secrets() {
        let mut form = FormState::typed([
            ("email".to_string(), "ana@example.com".to_string()),
            ("password".to_string(), "secret".to_string()),
            ("Password_Confirmation".to_string(), "secret".to_string()),
            ("captcha_field".to_string(), "x".to_string()),
            ("comment".to_string(), "y".repeat(3_000)),
            ("bio_html".to_string(), "<script>".to_string()),
            ("n".repeat(101), "z".to_string()),
        ]);
        assert!(form.is_accepted());
        assert_eq!(form.old.keys().collect::<Vec<_>>(), ["comment", "email"]);
        assert_eq!(form.old["comment"].len(), 2_000);

        let flood = FormState::typed((0..1_000).map(|at| (format!("field{at}"), "x".repeat(2_000))));
        assert!(flood.old.len() <= 16, "a form never fills the session");

        form.refuse("email", "Taken").refuse("email", "Too long");
        assert!(!form.is_accepted());
        assert_eq!(form.errors["email"], ["Taken", "Too long"]);
        assert!(!format!("{form:?}").contains("ana@example.com"));
    }
}
