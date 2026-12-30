//! Feature-Test: the public guide for template authors lists every allowed function, filter and test, and the
//! variables of every screen.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-story US-TPL-001

use gp247_front::frontend_template_dev::ScreenId;
use gp247_front::frontend_template_dev::application::theme_engine::{
    ALLOWED_FUNCTIONS, ALLOWED_TESTS, allowed_filters,
};
use gp247_front::frontend_template_dev::domain::data_map::DataMap;

const GUIDE: &str = include_str!("../docs/templates.md");

fn assert_listed(kind: &str, names: impl IntoIterator<Item = String>) {
    let missing: Vec<String> = names
        .into_iter()
        .filter(|name| !GUIDE.contains(&format!("`{name}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "the template guide does not list these {kind}: {}",
        missing.join(", ")
    );
}

/// The guide lists every function, filter and test a template may use.
#[test]
fn the_template_guide_lists_every_allowed_function_filter_and_test() {
    assert_listed("functions", ALLOWED_FUNCTIONS.iter().map(ToString::to_string));
    assert_listed("filters", allowed_filters().map(ToString::to_string));
    assert_listed("tests", ALLOWED_TESTS.iter().map(ToString::to_string));
}

/// The guide lists every screen with its view file and every variable a screen receives.
#[test]
fn the_template_guide_lists_the_variables_of_every_screen() {
    let map = DataMap::embedded();
    for screen in ScreenId::ALL {
        let heading = format!("### {} — `{}`", screen.code(), screen.view());
        assert!(
            GUIDE.contains(&heading),
            "the template guide has no section `{heading}`"
        );
    }
    assert_listed("common variables", map.common.iter().map(|var| var.name.clone()));
    assert_listed(
        "screen variables",
        map.screens
            .iter()
            .flat_map(|screen| screen.vars.iter().map(|var| var.name.clone())),
    );
}
