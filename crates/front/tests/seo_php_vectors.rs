//! The pure SEO rules give the same answers as S-Cart PHP on vectors produced by the PHP functions themselves
//! (`tests/vectors/seo_vectors.json`, see its `SOURCE`).
// @aidlc-unit seo
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-title-template

use gp247_front::seo::domain::{glob, path, title};
use serde_json::Value;

/// The vector file.
fn vectors() -> Value {
    serde_json::from_str(include_str!("vectors/seo_vectors.json")).expect("valid vector file")
}

/// Rows of one vector group.
fn rows(name: &str) -> Vec<Value> {
    vectors()[name].as_array().cloned().unwrap_or_default()
}

#[test]
fn redirect_paths_normalise_exactly_as_in_php() {
    let cases = rows("normalize_path");
    assert!(cases.len() >= 10);
    for case in cases {
        let (input, expected) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        assert_eq!(path::normalize_path(input), expected, "{input}");
    }
}

#[test]
fn sitemap_exclusion_patterns_match_as_in_php() {
    for case in rows("glob") {
        let (pattern, text, expected) = (
            case[0].as_str().unwrap(),
            case[1].as_str().unwrap(),
            case[2].as_bool().unwrap(),
        );
        // WHY (rust_deviation): PHP fnmatch compares bytes, so `?` never matches a multi-byte character; Rust and the
        // PostgreSQL regular expression used in the sitemap query compare characters.
        if pattern.contains('?') && !text.is_ascii() {
            assert!(glob::matches(pattern, text), "{pattern} / {text}");
            continue;
        }
        assert_eq!(glob::matches(pattern, text), expected, "{pattern} / {text}");
    }
}

#[test]
fn title_templates_replace_placeholders_once_as_in_php() {
    for case in rows("title_template") {
        let (page, template, site, expected) = (
            case[0].as_str().unwrap(),
            case[1].as_str().unwrap(),
            case[2].as_str().unwrap(),
            case[3].as_str().unwrap(),
        );
        assert_eq!(title::apply_template(page, template, "", site), expected, "{template}");
    }
}
