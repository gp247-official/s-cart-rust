//! Countries a new site starts with: ISO 3166-1 alpha-2 (ADR-installer-deploy-fresh-install-defaults F9).
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-adr ADR-installer-deploy-fresh-install-defaults

/// `[[code, English name], …]`, sorted by name.
const COUNTRIES: &str = include_str!("../../../resources/seed/countries.json");

/// Code and English name of every country, sorted by name.
///
/// # Errors
///
/// The embedded list is not valid JSON (a broken build, caught by the unit tests).
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub fn countries() -> Result<Vec<(String, String)>, serde_json::Error> {
    serde_json::from_str(COUNTRIES)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn the_list_is_iso_3166_with_one_row_per_code() {
        let rows = countries().expect("valid list");
        let codes: BTreeSet<&str> = rows.iter().map(|(code, _)| code.as_str()).collect();
        assert_eq!((rows.len(), codes.len()), (249, 249));
        assert!(
            codes
                .iter()
                .all(|code| code.len() == 2 && code.chars().all(|c| c.is_ascii_uppercase()))
        );
        assert!(
            rows.iter()
                .all(|(_, name)| !name.trim().is_empty() && !name.contains('\\'))
        );
        // Codes S-Cart PHP lacks, and withdrawn ones it still has.
        assert!(
            ["AF", "CD", "CW", "TL", "VI", "VN"]
                .iter()
                .all(|code| codes.contains(code))
        );
        assert!(["AN", "FX", "TP", "ZR"].iter().all(|code| !codes.contains(code)));
    }
}
