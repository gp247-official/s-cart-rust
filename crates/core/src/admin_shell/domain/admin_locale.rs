//! Which language the admin area speaks (S-Cart PHP `Localization` middleware): the language the administrator
//! chose when it is still offered, else the store's language when offered, else the first offered language.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-admin-client-i18n

use crate::kernel::Locale;

/// The admin language among `offered` (active languages in display order).
///
/// Parameters:
///   - `chosen`: the language kept in the session, if any.
///   - `store_default`: the language of the store, if known.
///   - `offered`: codes of the active admin languages, in display order.
///
/// Returns the first of `chosen`, `store_default` that is offered, else the first offered language, else English
/// (a site whose languages were all switched off still renders).
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub fn choose_locale(chosen: Option<&str>, store_default: Option<&str>, offered: &[&str]) -> Locale {
    [chosen, store_default]
        .into_iter()
        .flatten()
        .chain(offered.first().copied())
        .filter(|code| offered.contains(code))
        .find_map(|code| Locale::parse(code).ok())
        .unwrap_or_else(Locale::fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFERED: [&str; 3] = ["vi", "en", "ja"];

    #[test]
    fn the_chosen_language_wins_while_it_is_offered() {
        assert_eq!(choose_locale(Some("ja"), Some("en"), &OFFERED).as_str(), "ja");
    }

    #[test]
    fn a_language_no_longer_offered_falls_back_to_the_store_then_the_first_offered() {
        assert_eq!(choose_locale(Some("fr"), Some("en"), &OFFERED).as_str(), "en");
        assert_eq!(choose_locale(Some("fr"), Some("de"), &OFFERED).as_str(), "vi");
        assert_eq!(choose_locale(None, None, &OFFERED).as_str(), "vi");
    }

    #[test]
    fn no_offered_language_still_renders_in_english() {
        assert_eq!(choose_locale(Some("ja"), Some("vi"), &[]).as_str(), "en");
    }
}
