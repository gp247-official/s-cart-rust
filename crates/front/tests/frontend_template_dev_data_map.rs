//! Feature-Test: the shared data map lists every screen's variables, matches the PHP documents, and lets a
//! handler check that it provides what templates are promised.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-shared-data-map
// @aidlc-story US-TPL-001
// @aidlc-story US-TPL-002
// @aidlc-adr ADR-frontend-template-dev-materialized-data-map

use std::path::Path;

use gp247_front::frontend_template_dev::ScreenId;
use gp247_front::frontend_template_dev::domain::data_map::{DataMap, PhpDataMap, Tag};
use gp247_front::frontend_template_dev::testing::{assert_screen_context, sample_context};

/// A context that misses a data map variable is reported with the missing variable's name.
#[test]
#[should_panic(expected = "page")]
fn a_context_missing_a_data_map_variable_is_reported_by_name() {
    let mut context = sample_context(ScreenId::PageDetail);
    context.as_object_mut().unwrap().remove("page");
    assert_screen_context(ScreenId::PageDetail, &context, &[]);
}

/// A context with every variable passes, and conditional variables are required only when their condition holds.
#[test]
fn a_complete_context_passes_and_conditional_variables_follow_their_condition() {
    assert_screen_context(ScreenId::PageDetail, &sample_context(ScreenId::PageDetail), &[]);
    let missing =
        DataMap::embedded().missing_keys(ScreenId::PageDetail, &sample_context(ScreenId::PageDetail), &["image"]);
    assert_eq!(missing, ["og_image"]);
}

/// The data map has all 26 screens, each variable classified as common, per-screen or conditional.
#[test]
fn the_data_map_has_all_screens_with_classified_variables() {
    let map = DataMap::embedded();
    assert_eq!(map.screens.len(), 26);
    for screen in ScreenId::ALL {
        let spec = map.screen(screen).unwrap_or_else(|| panic!("{screen} is missing"));
        assert!(
            spec.vars.iter().all(|var| matches!(var.tag, Tag::S | Tag::D)),
            "{screen}"
        );
        assert!(
            spec.vars
                .iter()
                .filter(|var| var.tag == Tag::D)
                .all(|var| var.condition.is_some()),
            "{screen}: every conditional variable names its condition"
        );
    }
    assert!(map.common.iter().all(|var| matches!(var.tag, Tag::C | Tag::D)));
    assert!(!map.appendix.is_empty());
}

/// The Rust data map matches the PHP data map documents; run with `--ignored` and `GP247_PHP_DOCS` naming them.
#[test]
#[ignore = "needs GP247_PHP_DOCS (the PHP aidlc-docs directory)"]
fn the_data_map_matches_the_php_documents() {
    let docs = std::env::var("GP247_PHP_DOCS").expect("GP247_PHP_DOCS names the PHP aidlc-docs directory");
    let dir = Path::new(&docs).join("design-artifacts/frontend-datamap");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let index = read("_index.md");
    let screens: Vec<String> = [
        "frontend_datamap_common.md",
        "frontend_datamap_front.md",
        "frontend_datamap_shop_storefront.md",
        "frontend_datamap_shop_account.md",
    ]
    .iter()
    .map(|name| read(name))
    .collect();
    let borrowed: Vec<&str> = screens.iter().map(String::as_str).collect();
    let php = PhpDataMap::parse(&index, &borrowed).expect("parse the PHP data map");
    let drift = DataMap::embedded().drift(&php);
    assert!(
        drift.is_empty(),
        "the data map drifted from the PHP documents:\n{}",
        drift.join("\n")
    );
}
