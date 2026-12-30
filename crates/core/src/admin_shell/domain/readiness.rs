//! What a configuration form still needs before the feature behind it works (S-Cart PHP `ReadinessCheck`). Its levels are
//! not those of the system alerts: an error here keeps one feature from working, not the site from being safe.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-config-form-readiness
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use serde::Serialize;

/// Outcome of a condition, most pressing first.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-form-readiness
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadinessState {
    /// The feature does not work.
    Error,
    /// It works, but not as one would expect.
    Warning,
    /// Met.
    Ok,
}

/// A condition as the form shows it.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-form-readiness
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadinessItem {
    /// Stable key.
    pub key: String,
    /// Outcome.
    pub state: ReadinessState,
    /// Translated text.
    pub message: String,
    /// Where to fix it.
    pub fix_url: Option<String>,
    /// Translated label of that link.
    pub fix_label: Option<String>,
}

/// `items` with what is missing first; conditions of one outcome keep the order they were declared in.
pub fn pressing_first(mut items: Vec<ReadinessItem>) -> Vec<ReadinessItem> {
    items.sort_by_key(|item| item.state);
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_missing_comes_first() {
        let item = |key: &str, state| ReadinessItem {
            key: key.into(),
            state,
            message: String::new(),
            fix_url: None,
            fix_label: None,
        };
        let items = vec![
            item("a", ReadinessState::Ok),
            item("b", ReadinessState::Warning),
            item("c", ReadinessState::Error),
            item("d", ReadinessState::Warning),
        ];
        let keys: Vec<_> = pressing_first(items).into_iter().map(|item| item.key).collect();
        assert_eq!(keys, ["c", "b", "d", "a"]);
    }
}
