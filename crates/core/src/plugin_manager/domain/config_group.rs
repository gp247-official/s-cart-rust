//! Configuration groups of the plugin list (S-Cart PHP `gp247_plugin_config_group`): a fixed, ordered set of
//! groups a plugin's `configCode` falls in — a code that names one of them exactly, everything else (unknown or
//! empty) in `Other`. One source for the chips, their counts and each row's group.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-config-code-filter

use std::collections::BTreeMap;

/// The groups in display order; `Other` is always last.
pub const CONFIG_GROUPS: [&str; 8] = [
    "Payment",
    "Shipping",
    "Promotion",
    "Marketing",
    "Content",
    "Business",
    "Security",
    OTHER,
];

/// The group of codes that name no other group.
pub const OTHER: &str = "Other";

/// The group of `code`: itself when it names a group, else `Other`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-config-code-filter
pub fn config_group(code: &str) -> &'static str {
    CONFIG_GROUPS
        .iter()
        .find(|group| **group != OTHER && **group == code)
        .copied()
        .unwrap_or(OTHER)
}

/// Raw categories to ask the marketplace for, for the `chosen` groups: those to include, and those to leave out
/// (choosing `Other` means every category that names no group). Both are empty when nothing is chosen.
///
/// AI-DLC: unit plugin-manager · story US-PLG-config-code-filter
pub fn group_codes(chosen: &[String]) -> (Vec<String>, Vec<String>) {
    let named = || CONFIG_GROUPS.iter().filter(|group| **group != OTHER);
    let include = named()
        .filter(|group| chosen.iter().any(|c| c == *group))
        .map(|group| (*group).to_string())
        .collect();
    let leave_out = if chosen.iter().any(|c| c == OTHER) {
        named().map(|group| (*group).to_string()).collect()
    } else {
        Vec::new()
    };
    (include, leave_out)
}

/// Each group in display order with how many items of raw categories `counts` fall in it.
///
/// AI-DLC: unit plugin-manager · story US-PLG-config-code-filter
pub fn counts_of_codes(counts: &BTreeMap<String, u64>) -> Vec<(&'static str, u64)> {
    CONFIG_GROUPS
        .iter()
        .map(|group| {
            let items = counts
                .iter()
                .filter(|(code, _)| config_group(code) == *group)
                .fold(0_u64, |sum, (_, count)| sum.saturating_add(*count));
            (*group, items)
        })
        .collect()
}

/// Translation key of the label of `group` (`admin.menu_titles.plugin_group_<group>`, as in S-Cart PHP).
///
/// AI-DLC: unit plugin-manager · story US-PLG-config-code-filter
pub fn group_label(group: &str) -> String {
    format!("admin.menu_titles.plugin_group_{}", group.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_naming_a_group_is_that_group_and_anything_else_is_other() {
        assert_eq!(config_group("Payment"), "Payment");
        assert_eq!(config_group("Security"), "Security");
        assert_eq!(config_group("payment"), OTHER);
        assert_eq!(config_group("Total"), OTHER);
        assert_eq!(config_group(""), OTHER);
        assert_eq!(config_group("Other"), OTHER);
        assert_eq!(CONFIG_GROUPS.last(), Some(&OTHER));
    }

    #[test]
    fn labels_are_the_shared_php_keys() {
        assert_eq!(group_label("Payment"), "admin.menu_titles.plugin_group_payment");
        assert_eq!(group_label(OTHER), "admin.menu_titles.plugin_group_other");
    }

    #[test]
    fn chosen_groups_become_the_categories_to_ask_for() {
        let chosen = |list: &[&str]| group_codes(&list.iter().map(|g| (*g).to_string()).collect::<Vec<_>>());
        assert_eq!(chosen(&[]), (vec![], vec![]));
        assert_eq!(chosen(&["Payment", "odd"]), (vec!["Payment".to_string()], vec![]));
        let (include, leave_out) = chosen(&["Shipping", "Other"]);
        assert_eq!(include, ["Shipping"]);
        assert_eq!(leave_out.len(), CONFIG_GROUPS.len() - 1);
        assert!(!leave_out.contains(&OTHER.to_string()));
    }

    #[test]
    fn category_counts_add_up_by_group() {
        let counts = BTreeMap::from([
            ("Payment".to_string(), 2),
            (String::new(), 3),
            ("Zoo".to_string(), u64::MAX),
        ]);
        let found = counts_of_codes(&counts);
        assert_eq!(found[0], ("Payment", 2));
        assert_eq!(found.last(), Some(&(OTHER, u64::MAX)));
    }
}
