//! The shared data map as a machine-readable snapshot: which variables each screen receives.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-shared-data-map
// @aidlc-adr ADR-frontend-template-dev-materialized-data-map

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::screen::ScreenId;

/// The snapshot embedded in the binary.
const DATA_MAP_JSON: &str = include_str!("../../../resources/datamap/datamap.json");

/// Context keys the platform reserves; a handler never fills them and a template may always read them.
/// Context key of the hidden per-render state (prints nothing, cannot be listed).
pub const STATE_KEY: &str = "__gp247";

/// Context key of the names of the block views placed on the page, which a screen must not print again.
pub const PLACED_BLOCKS_KEY: &str = "placed_blocks";

/// Context keys the platform sets on every screen; a handler cannot provide them.
pub const RESERVED_KEYS: [&str; 5] = ["blocks", "hooks", PLACED_BLOCKS_KEY, "theme", STATE_KEY];

/// The data map snapshot (`resources/datamap/datamap.json`).
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-shared-data-map
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DataMap {
    /// Major version; a breaking change (a variable removed or renamed) increases it.
    pub version: u32,
    /// Variables every screen receives.
    pub common: Vec<Variable>,
    /// Sample values of the common variables, merged into every screen fixture.
    pub common_fixture: Map<String, Value>,
    /// One entry per screen.
    pub screens: Vec<ScreenSpec>,
    /// How each PHP variable is carried over: kept, reshaped, or not applicable.
    pub appendix: Vec<AppendixEntry>,
}

/// One variable of the data map.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Variable {
    /// Name in the template context.
    pub name: String,
    /// Name in the PHP data map (without `$`), when it exists there.
    #[serde(default)]
    pub php: Option<String>,
    /// Common, screen-specific or dependent.
    pub tag: Tag,
    /// Shape of the value.
    #[serde(rename = "type")]
    pub kind: String,
    /// For a dependent variable: the condition under which it is present (`logged_in`, `captcha`).
    #[serde(default)]
    pub condition: Option<String>,
    /// What it holds.
    #[serde(default)]
    pub description: String,
}

/// Classification of a variable, as in the PHP data map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Tag {
    /// Present on every screen.
    C,
    /// Present on this screen.
    S,
    /// Present on this screen when its condition holds.
    D,
}

/// The variables and sample data of one screen.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ScreenSpec {
    /// Data map id (`F01`).
    pub id: String,
    /// Layout key, `None` for screens without the main layout.
    pub layout_page: Option<String>,
    /// View file inside `views/`.
    pub view: String,
    /// Screen variables (common ones are in [`DataMap::common`]).
    pub vars: Vec<Variable>,
    /// Sample values for validation dry-runs and tests.
    pub fixture: Map<String, Value>,
}

/// How a PHP variable maps to the template context.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AppendixEntry {
    /// PHP name (without `$`) or helper.
    pub php: String,
    /// Kept, reshaped or not applicable.
    pub kind: AppendixKind,
    /// Replacement keys or fields, when any.
    #[serde(default)]
    pub rust: Option<String>,
    /// Why.
    #[serde(default)]
    pub note: String,
}

/// Carry-over of a PHP variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppendixKind {
    /// Same name and meaning.
    Keep,
    /// Replaced by prepared data under other keys or fields.
    Reshape,
    /// No equivalent (the platform covers it another way).
    NotApplicable,
}

impl DataMap {
    /// The snapshot embedded in the binary.
    ///
    /// # Panics
    ///
    /// Never in a released build: the embedded file is parsed by a unit test.
    pub fn embedded() -> &'static DataMap {
        static MAP: OnceLock<DataMap> = OnceLock::new();
        MAP.get_or_init(|| serde_json::from_str(DATA_MAP_JSON).expect("embedded data map is valid (unit-tested)"))
    }

    /// The entry of `screen`.
    pub fn screen(&self, screen: ScreenId) -> Option<&ScreenSpec> {
        self.screens.iter().find(|spec| spec.id == screen.code())
    }

    /// Names the context of `screen` must hold: common and screen variables, plus dependent ones whose condition
    /// is listed in `conditions`.
    pub fn required(&self, screen: ScreenId, conditions: &[&str]) -> Vec<&str> {
        let screen_vars = self.screen(screen).map(|spec| spec.vars.as_slice()).unwrap_or_default();
        self.common
            .iter()
            .chain(screen_vars)
            .filter(|var| match var.tag {
                Tag::C | Tag::S => true,
                Tag::D => var
                    .condition
                    .as_deref()
                    .is_some_and(|condition| conditions.contains(&condition)),
            })
            .map(|var| var.name.as_str())
            .collect()
    }

    /// Required names absent from `context` (a JSON object), in data map order.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-TPL-002
    pub fn missing_keys(&self, screen: ScreenId, context: &Value, conditions: &[&str]) -> Vec<String> {
        let object = context.as_object();
        self.required(screen, conditions)
            .into_iter()
            .filter(|name| !object.is_some_and(|object| object.contains_key(*name)))
            .map(str::to_string)
            .collect()
    }

    /// Every name a template rendering `screen` may read: common, screen and reserved keys.
    pub fn known_names(&self, screen: Option<ScreenId>) -> BTreeSet<&str> {
        let screen_vars = screen
            .and_then(|screen| self.screen(screen))
            .map(|spec| spec.vars.as_slice())
            .unwrap_or_default();
        self.common
            .iter()
            .chain(screen_vars)
            .map(|var| var.name.as_str())
            .chain(RESERVED_KEYS)
            .collect()
    }

    /// Sample context of `screen`: the common fixture overlaid with the screen fixture.
    pub fn fixture(&self, screen: ScreenId) -> Value {
        let mut merged = self.common_fixture.clone();
        if let Some(spec) = self.screen(screen) {
            merged.extend(spec.fixture.clone());
        }
        Value::Object(merged)
    }

    /// Differences between this snapshot and the PHP data map documents; empty when they agree.
    ///
    /// Compares the screen ids, then per screen the PHP names of screen and dependent variables. A PHP variable
    /// the appendix marks reshaped or not applicable is not expected in the snapshot.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-shared-data-map
    pub fn drift(&self, php: &PhpDataMap) -> Vec<String> {
        let mut drift = Vec::new();
        let ours: BTreeSet<&str> = self.screens.iter().map(|spec| spec.id.as_str()).collect();
        let theirs: BTreeSet<&str> = php.screens.keys().map(String::as_str).collect();
        for id in theirs.difference(&ours) {
            drift.push(format!("screen {id} is in the PHP data map but not in the snapshot"));
        }
        for id in ours.difference(&theirs) {
            drift.push(format!("screen {id} is in the snapshot but not in the PHP data map"));
        }
        let carried_elsewhere: BTreeSet<&str> = self
            .appendix
            .iter()
            .filter(|entry| entry.kind != AppendixKind::Keep)
            .map(|entry| entry.php.as_str())
            .collect();
        for spec in &self.screens {
            let Some(php_vars) = php.screens.get(&spec.id) else {
                continue;
            };
            let snapshot: BTreeSet<&str> = spec.vars.iter().filter_map(|var| var.php.as_deref()).collect();
            for name in php_vars {
                if !snapshot.contains(name.as_str()) && !carried_elsewhere.contains(name.as_str()) {
                    drift.push(format!(
                        "{}: PHP variable ${name} is missing from the snapshot",
                        spec.id
                    ));
                }
            }
            for name in &snapshot {
                if !php_vars.contains(*name) {
                    drift.push(format!(
                        "{}: snapshot variable ${name} is not in the PHP data map",
                        spec.id
                    ));
                }
            }
        }
        drift
    }
}

/// Screens and variables read from the PHP data map documents (markdown).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PhpDataMap {
    /// Screen id → PHP names of its screen and dependent variables.
    pub screens: BTreeMap<String, BTreeSet<String>>,
}

impl PhpDataMap {
    /// Parses the PHP data map: `index` is `_index.md` (the screen list), `screens` the screen documents.
    ///
    /// # Errors
    ///
    /// A message when the index lists no screen or a listed screen has no section, so a format change in the
    /// PHP documents fails loudly instead of matching nothing.
    pub fn parse(index: &str, screens: &[&str]) -> Result<Self, String> {
        let mut map = PhpDataMap::default();
        for line in index.lines() {
            if let Some(id) = table_cells(line).get(1).filter(|cell| is_screen_id(cell)) {
                map.screens.insert((*id).to_string(), BTreeSet::new());
            }
        }
        if map.screens.is_empty() {
            return Err("the PHP data map index lists no screen (did the table format change?)".to_string());
        }
        let mut seen = BTreeSet::new();
        for document in screens {
            let mut current: Option<String> = None;
            for line in document.lines() {
                if let Some(heading) = line.strip_prefix("## ") {
                    current = heading
                        .split_whitespace()
                        .next()
                        .filter(|id| is_screen_id(id))
                        .map(str::to_string);
                    if let Some(id) = &current {
                        seen.insert(id.clone());
                    }
                    continue;
                }
                let (Some(id), cells) = (&current, table_cells(line)) else {
                    continue;
                };
                let (Some(name), Some(tag)) = (cells.get(1), cells.get(2)) else {
                    continue;
                };
                let Some(name) = name.strip_prefix("`$").and_then(|rest| rest.strip_suffix('`')) else {
                    continue;
                };
                if *tag == "[S]" || *tag == "[D]" {
                    map.screens.entry(id.clone()).or_default().insert(name.to_string());
                }
            }
        }
        if let Some(id) = map.screens.keys().find(|id| !seen.contains(*id)) {
            return Err(format!("screen {id} is listed in the PHP index but has no section"));
        }
        Ok(map)
    }
}

/// Cells of a markdown table row, trimmed; index 0 is the empty text before the first `|`.
fn table_cells(line: &str) -> Vec<&str> {
    if !line.trim_start().starts_with('|') {
        return Vec::new();
    }
    line.split('|').map(str::trim).collect()
}

fn is_screen_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 3 && b"FSAU".contains(&bytes[0]) && bytes[1].is_ascii_digit() && bytes[2].is_ascii_digit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_snapshot_covers_every_screen() {
        let map = DataMap::embedded();
        assert_eq!(map.screens.len(), 26);
        for screen in ScreenId::ALL {
            let spec = map.screen(screen).unwrap_or_else(|| panic!("{screen} missing"));
            assert_eq!(spec.view, screen.view(), "{screen}");
            assert_eq!(spec.layout_page.as_deref(), screen.layout_page(), "{screen}");
        }
    }

    #[test]
    fn every_fixture_satisfies_its_own_screen() {
        let map = DataMap::embedded();
        for screen in ScreenId::ALL {
            let missing = map.missing_keys(screen, &map.fixture(screen), &[]);
            assert!(missing.is_empty(), "{screen}: {missing:?}");
        }
    }

    #[test]
    fn reports_missing_keys_by_name() {
        let map = DataMap::embedded();
        let mut context = map.fixture(ScreenId::ProductDetail);
        context.as_object_mut().unwrap().remove("product");
        context.as_object_mut().unwrap().remove("title");
        let missing = map.missing_keys(ScreenId::ProductDetail, &context, &[]);
        assert!(
            missing.contains(&"product".to_string()) && missing.contains(&"title".to_string()),
            "{missing:?}"
        );
        assert!(map.missing_keys(ScreenId::Home, &Value::Null, &[]).len() > 3);
    }

    #[test]
    fn dependent_variables_are_required_only_under_their_condition() {
        let map = DataMap::embedded();
        let without = map.required(ScreenId::Register, &[]);
        let with = map.required(ScreenId::Register, &["captcha"]);
        assert!(!without.contains(&"captcha_html") && with.contains(&"captcha_html"));
    }

    #[test]
    fn known_names_include_reserved_keys() {
        let names = DataMap::embedded().known_names(Some(ScreenId::Home));
        for key in RESERVED_KEYS.iter().chain(&["title", "layout_page"]) {
            assert!(names.contains(key), "{key}");
        }
    }

    const INDEX: &str = "| # | Màn | Layout |\n|---|---|---|\n| F01 | Home | `front_home` |\n| S02 | Product | x |\n";
    const SCREENS: &str = "## F01 — Home\n| Biến | Tag |\n|---|---|\n| `$title` | [S] | string |\n\
        | `$modelBanner` | [C] | x |\n| *(biến [C])* | [C] | — |\n## S02 — Product\n| `$product` | [S] | x |\n\
        | `$og_image` | [D] | x |\n| `$extra` | [S] | x |\n";

    #[test]
    fn parses_php_markdown_tables() {
        let php = PhpDataMap::parse(INDEX, &[SCREENS]).unwrap();
        assert_eq!(php.screens["F01"], BTreeSet::from(["title".to_string()]));
        assert_eq!(php.screens["S02"].len(), 3);
    }

    #[test]
    fn parse_fails_loudly_on_unknown_formats() {
        assert!(PhpDataMap::parse("no table", &[]).is_err());
        assert!(PhpDataMap::parse(INDEX, &["## F01 — Home\n"]).is_err());
    }

    #[test]
    fn drift_lists_screens_and_variables_on_either_side() {
        let php = PhpDataMap::parse(INDEX, &[SCREENS]).unwrap();
        let drift = DataMap::embedded().drift(&php);
        assert!(
            drift.iter().any(|d| d.contains("screen U04 is in the snapshot")),
            "{drift:?}"
        );
        assert!(
            drift.iter().any(|d| d.contains("S02: PHP variable $extra")),
            "{drift:?}"
        );
        assert!(
            drift.iter().any(|d| d.contains("S02: snapshot variable $productId")),
            "{drift:?}"
        );
    }
}
