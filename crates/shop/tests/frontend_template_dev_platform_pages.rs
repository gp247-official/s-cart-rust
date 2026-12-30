//! Feature-Test: a template author may start from the pages of the platform — a package holding a copy of every
//! platform page of the front and the shop is accepted, so the data map declares every name those pages read.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-shared-data-map
// @aidlc-story US-frontend-template-dev-jinja-package-format

mod support;

use std::path::Path;

use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{copy_dir, install_and_activate, scratch_dir};
use laravel::testing::prelude::*;
use support::storefront::create;

/// A package made of copies of every platform page installs, once it declares the script some of them carry.
#[laravel::test(app = create)]
async fn a_template_made_of_copies_of_the_platform_pages_installs(_app: Application) {
    assert_test_database().await;
    let package = scratch_dir("platform-pages");
    let manifest = serde_json::json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "template", "configGroup": "Templates",
        "configKey": "PlatformCopy", "configCode": "PlatformCopy", "name": "PlatformCopy", "version": "1.0",
        "auth": "Test", "permissions": ["storefront.scripts"], "jinja": { "dataMap": "1", "screens": [], "options": [] }
    });
    std::fs::write(package.join("gp247.json"), manifest.to_string()).expect("write manifest");
    let shop = Path::new(env!("CARGO_MANIFEST_DIR"));
    for crate_dir in [shop.join("../front"), shop.to_path_buf()] {
        copy_dir(&crate_dir.join("resources/theme/base"), &package.join("views"));
    }
    if let Err(refused) = install_and_activate(&package).await {
        panic!("the platform pages are refused: {refused:#?}");
    }
}
