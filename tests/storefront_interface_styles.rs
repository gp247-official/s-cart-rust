//! Feature-Test (app level): every class the storefront screens use is styled by the stylesheet shoppers download, the
//! pages fetch nothing from another server, and the stylesheet stays small.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-styled-screens
// @aidlc-story US-admin-shell-inertia-react-shell
// @aidlc-adr ADR-frontend-template-dev-shared-component-stylesheet

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Classes without styles of their own: each only marks a screen for a script, a test or a template of a third party.
const HOOKS: &[(&str, &str)] = &[
    ("gp247-column", "one column of the page; each side has its own style"),
    ("gp247-compare", "marks the comparison region"),
    ("gp247-home", "marks the home page"),
    ("gp247-listing", "marks a product list"),
    ("gp247-menu__item", "marks one entry of the base menu"),
    ("gp247-page", "marks a content page"),
    ("gp247-wishlist", "marks the wish list"),
];

/// A folder of the repository.
fn folder(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// Every `.html` file under `dir`.
fn views(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir)
        .expect("folder")
        .map(|entry| entry.expect("entry").path())
    {
        if entry.is_dir() {
            views(&entry, found);
        } else if entry.extension().is_some_and(|extension| extension == "html") {
            found.push(entry);
        }
    }
}

/// Views a shopper of a new shop can meet: the shipped template, the base screens and the built-in plugins.
fn storefront_views() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in [
        "templates/GP247Front/views",
        "crates/front/resources/theme/base",
        "crates/shop/resources/theme/base",
        "extensions/product-rating/resources/views",
    ] {
        views(&folder(dir), &mut found);
    }
    assert!(found.len() > 30, "the views moved: {found:?}");
    found
}

/// Names starting with `gp247-` or `gpf-` in `text` that `before` accepts by the character in front of them.
fn names(text: &str, before: impl Fn(char) -> bool) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for prefix in ["gp247-", "gpf-"] {
        for (at, _) in text.match_indices(prefix) {
            if text[..at].chars().next_back().is_some_and(&before) {
                let name: String = text[at..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    .collect();
                found.insert(name);
            }
        }
    }
    found
}

/// Values of the `class` attributes of a view.
fn class_attributes(view: &str) -> String {
    view.split("class=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The stylesheet of the shipped template, as shoppers download it.
fn stylesheet() -> String {
    std::fs::read_to_string(folder("templates/GP247Front/public/css/gp247front.css")).expect("built stylesheet")
}

/// Every class used in a storefront view has a style, or is listed as a hook with its reason.
#[test]
fn every_class_used_in_a_storefront_view_is_styled() {
    let styled = names(&stylesheet(), |c| c == '.');
    let hooks: BTreeMap<_, _> = HOOKS.iter().copied().collect();
    let mut bare = BTreeMap::new();
    for path in storefront_views() {
        let view = std::fs::read_to_string(&path).expect("view");
        for class in names(&class_attributes(&view), |c| c == ' ' || c == '}') {
            // A name built from a value (`gp247-notice--{{ kind }}`) is styled when one of its values is.
            let known = match class.ends_with('-') {
                true => styled.iter().any(|name| name.starts_with(&class)),
                false => styled.contains(&class) || hooks.contains_key(class.as_str()),
            };
            if !known {
                bare.entry(class).or_insert_with(|| path.clone());
            }
        }
    }
    assert!(bare.is_empty(), "classes without a style: {bare:#?}");
}

/// The list of hooks only names classes that are still used and still have no style.
#[test]
fn the_list_of_hooks_is_not_out_of_date() {
    let styled = names(&stylesheet(), |c| c == '.');
    let used: String = storefront_views()
        .iter()
        .map(|path| class_attributes(&std::fs::read_to_string(path).expect("view")) + " ")
        .collect();
    let used = names(&format!(" {used}"), |c| c == ' ' || c == '}');
    for (class, reason) in HOOKS {
        assert!(used.contains(*class), "`{class}` ({reason}) is no longer used");
        assert!(!styled.contains(*class), "`{class}` has a style now");
    }
}

/// Neither the storefront nor the admin area loads a font, a script or a stylesheet from another server.
#[test]
fn pages_load_nothing_from_another_server() {
    let mut files = storefront_views();
    files.push(folder("resources/views/app.html"));
    for path in files {
        let view = std::fs::read_to_string(&path).expect("view");
        for tag in view
            .split('<')
            .filter(|tag| tag.starts_with("link") || tag.starts_with("script"))
        {
            let tag = tag.split('>').next().unwrap_or_default();
            assert!(!tag.contains("//"), "{} loads {tag}", path.display());
        }
    }
    for path in [
        "templates/GP247Front/public/css/gp247front.css",
        "resources/css/app.css",
    ] {
        let css = std::fs::read_to_string(folder(path)).expect("stylesheet");
        assert!(
            !css.contains("url(http") && !css.contains("url(//"),
            "{path} loads a file from another server"
        );
    }
}

/// The stylesheet of the storefront stays under 60 KB, about 12 KB as browsers receive it (NFR-PERF-interface-weight).
#[test]
fn the_storefront_stylesheet_stays_small() {
    let size = stylesheet().len();
    assert!(size <= 60 * 1024, "the stylesheet is {size} bytes");
}
