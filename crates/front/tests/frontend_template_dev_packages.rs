//! Feature-Test: template packages install only when safe, take effect at once, and serve their assets.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-story US-TPL-003
// @aidlc-adr ADR-frontend-template-dev-template-package-format
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

mod support;

use gp247_core::plugin_manager::application::lifecycle::LifecycleError;
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use laravel::testing::prelude::*;
use support::{install, storage, use_template};

/// Asserts the fixture `name` is refused with a problem mentioning `expected` and leaves nothing installed.
async fn assert_refused(name: &str, key: &str, expected: &str) {
    match install(name).await {
        Err(LifecycleError::Refused(problems)) => {
            assert!(
                problems.iter().any(|p| p.to_string().contains(expected)),
                "expected `{expected}` in {problems:#?}"
            );
        }
        other => panic!("{name} should be refused, got {other:?}"),
    }
    assert!(!storage().await.join(key).exists(), "{name} left a directory behind");
}

/// The smallest package (one layout, home and not-found screens) installs and its screens show its look.
#[laravel::test(app = support::create)]
async fn the_smallest_template_package_installs_and_its_screens_show_its_look(app: Application) {
    gp247_core::testing::assert_test_database().await;
    let package = install("mini").await.expect("install mini");
    assert_eq!((package.key.as_str(), package.version.as_str()), ("Mini", "1.0"));
    use_template("Mini").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.0""#)
        .assert_see(r#"<span class="badge">NEW</span>"#)
        .assert_see("--primary: #2563eb");
}

/// A package that calls a function outside the allowed list is refused and leaves no directory.
#[laravel::test(app = support::create)]
async fn a_package_calling_a_function_outside_the_allowed_list_is_refused_and_leaves_nothing(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_refused("bad-function", "BadFunction", "session").await;
}

/// A package carrying code or other forbidden files is refused.
#[laravel::test(app = support::create)]
async fn a_package_with_forbidden_files_is_refused(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_refused("bad-file", "BadFile", "views/screen/home.php").await;
}

/// A package without the Jinja section is not a template for this platform and is refused.
#[laravel::test(app = support::create)]
async fn a_package_without_the_jinja_section_is_refused(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_refused("no-jinja", "NoJinja", "jinja").await;
}

/// A template that tries to include a file outside its package is refused.
#[laravel::test(app = support::create)]
async fn a_template_cannot_read_files_outside_its_package(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_refused("traversal", "Traversal", "../gp247.json").await;
}

/// A template may only link to published storefront routes; a link to an admin route is refused.
#[laravel::test(app = support::create)]
async fn a_template_linking_to_an_unpublished_route_is_refused(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_refused("bad-route", "BadRoute", "admin.dashboard").await;
}

/// Installing the same version again is refused; a new version takes effect without a restart.
#[laravel::test(app = support::create)]
async fn reinstalling_a_version_is_refused_and_a_new_version_takes_effect_at_once(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini 1.0");
    use_template("Mini").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.0""#);
    let again = install("mini").await;
    assert!(
        matches!(&again, Err(error) if error.code() == Some(ProblemCode::AlreadyInstalled)),
        "{again:?}"
    );
    install("mini-v1.1").await.expect("install mini 1.1");
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.1""#);
}

/// The address of the stylesheet in the page `html` of the `Mini` template.
fn stylesheet(html: &str) -> String {
    let start = html.find("/theme-assets/Mini/").expect("a stylesheet");
    let address = &html[start..];
    address[..address.find('"').expect("the end of the address")].to_string()
}

/// Package assets load with a long cache lifetime from the address a page gives, and are never sniffed as another type. A cache
/// in front of the site may hand them to anybody, so they carry no cookie of whoever asked first.
#[laravel::test(app = support::create)]
async fn template_assets_load_with_a_long_cache_lifetime(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    let page = app.get("/__theme/F01").await;
    let address = stylesheet(&page.text());
    assert!(
        address.starts_with("/theme-assets/Mini/1.0/css/mini.css?id="),
        "{address}"
    );
    let response = app.get(address.as_str()).await;
    response
        .assert_ok()
        .assert_header("content-type", "text/css; charset=utf-8")
        .assert_header("cache-control", "public, max-age=31536000, immutable")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header_missing("set-cookie")
        .assert_see("--primary");
}

/// A file that changes gets a new address although the version stays, so no shopper keeps the old one; an address that
/// does not name the contents is checked with the server at every use, and costs nothing while the file is the same.
#[laravel::test(app = support::create)]
async fn a_changed_file_reaches_shoppers_although_the_version_stays(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    let old = stylesheet(&app.get("/__theme/F01").await.text());

    let root = storage().await.join("Mini/1.0");
    std::fs::write(root.join("public/css/mini.css"), ".changed { color: red }").expect("change the stylesheet");

    let new = stylesheet(&app.get("/__theme/F01").await.text());
    assert_ne!(old, new);
    app.get(new.as_str())
        .await
        .assert_ok()
        .assert_header("cache-control", "public, max-age=31536000, immutable")
        .assert_see(".changed");
    for address in [old.as_str(), "/theme-assets/Mini/1.0/css/mini.css"] {
        let response = app.get(address).await;
        response
            .assert_ok()
            .assert_header("cache-control", "no-cache")
            .assert_see(".changed");
        let tag = response.header("etag").expect("an etag").to_string();
        app.get(address)
            .header("if-none-match", tag)
            .await
            .assert_status(304)
            .assert_header_missing("set-cookie")
            .assert_header("cache-control", "no-cache");
        app.get(address)
            .header("if-none-match", "\"another\"")
            .await
            .assert_ok();
    }
}

/// SVG images of a package are served sandboxed so a script inside cannot run.
#[laravel::test(app = support::create)]
async fn template_svg_images_are_served_sandboxed(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    app.get("/theme-assets/Mini/1.0/img/logo.svg")
        .await
        .assert_ok()
        .assert_header(
            "content-security-policy",
            "sandbox; default-src 'none'; style-src 'unsafe-inline'",
        );
}

/// Asset paths that leave the package's public files, name another version or a missing template answer 404.
#[laravel::test(app = support::create)]
async fn asset_paths_outside_the_public_files_answer_not_found(app: Application) {
    gp247_core::testing::assert_test_database().await;
    install("mini").await.expect("install mini");
    for path in [
        "/theme-assets/Mini/1.0/..%2Fgp247.json",
        "/theme-assets/Mini/1.0/%2E%2E/gp247.json",
        "/theme-assets/Mini/1.0/..%5Cgp247.json",
        "/theme-assets/Mini/9.9/css/mini.css",
        "/theme-assets/Missing/1.0/css/mini.css",
        "/theme-assets/Mini/1.0/css/missing.css",
        "/theme-assets/Mini/1.0/views/layout.html",
    ] {
        app.get(path).await.assert_not_found();
    }
}

/// The sample styles of the base screens are served with the crate's assets.
#[laravel::test(app = support::create)]
async fn the_base_screen_styles_are_served(app: Application) {
    gp247_core::testing::assert_test_database().await;
    app.get("/vendor/front/theme/gp247-components.css")
        .await
        .assert_ok()
        .assert_see(".gp247-container");
}
