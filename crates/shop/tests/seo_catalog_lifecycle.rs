//! Feature-Test: SEO follows the catalog — renaming a brand keeps its old address alive with a 301, the SEO panel
//! of the edit form is saved with the brand and removed with it.
// @aidlc-unit seo
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-story US-SEO-content-meta
// @aidlc-story US-SEO-content-index-control
// @aidlc-adr ADR-seo-url-lifecycle-events
// @aidlc-adr ADR-seo-admin-panel-integration

mod support;

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::{create, owner};

const BRANDS: &str = "/gp247_admin/brand";

/// A brand form with `alias`.
fn brand(name: &str, alias: &str) -> Value {
    json!({ "name": name, "alias": alias, "image": "/a.png", "sort": "0", "status": "1" })
}

/// Id of the brand at `alias`.
async fn brand_id(alias: &str) -> String {
    db::query!("SELECT id FROM gp247_shop_brand WHERE alias = {alias}")
        .select_as::<String>()
        .await
        .expect("read brand")
        .into_iter()
        .next()
        .expect("brand exists")
}

/// `(to, status, source)` of the redirect starting at `from` in the root store.
async fn redirect_from(from: &str) -> Option<(String, i32, String)> {
    db::query!(
        "SELECT \"to\", status::int4, source FROM gp247_front_redirects WHERE store_id = '1' AND \"from\" = {from}"
    )
    .select_as::<(String, i32, String)>()
    .await
    .expect("read redirects")
    .into_iter()
    .next()
}

/// Sets a setting of the root store.
async fn setting(key: &str, value: &str) {
    db::query!("DELETE FROM gp247_admin_config WHERE key = {key} AND store_id = '1'")
        .update()
        .await
        .expect("config");
    db::query!("INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ('seo_redirect', {key}, {value}, 0, '1')")
        .insert()
        .await
        .expect("config");
    laravel::resolve::<CoreConfigRepository>()
        .await
        .expect("config repository")
        .invalidate(&StoreId::root())
        .await
        .expect("config cache");
}

/// Renaming a brand redirects its old address to the new one; a second rename sends every older address straight
/// to the newest, without a chain.
#[laravel::test(app = create)]
async fn renaming_a_brand_keeps_its_old_addresses_alive_without_chains(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(BRANDS)
        .acting_as(&owner)
        .json(brand("ZZ Brand", "zz-brand-a"))
        .await
        .assert_redirect();
    let id = brand_id("zz-brand-a").await;

    app.post(format!("{BRANDS}/{id}"))
        .acting_as(&owner)
        .json(brand("ZZ Brand", "zz-brand-b"))
        .await
        .assert_redirect();
    assert_eq!(
        redirect_from("/brand/zz-brand-a.html").await,
        Some(("/brand/zz-brand-b.html".to_string(), 1, "auto".to_string()))
    );
    app.get("/brand/zz-brand-a.html")
        .await
        .assert_moved_permanently()
        .assert_redirect_to("/brand/zz-brand-b.html");

    app.post(format!("{BRANDS}/{id}"))
        .acting_as(&owner)
        .json(brand("ZZ Brand", "zz-brand-c"))
        .await
        .assert_redirect();
    for old in ["/brand/zz-brand-a.html", "/brand/zz-brand-b.html"] {
        assert_eq!(
            redirect_from(old).await.map(|row| row.0),
            Some("/brand/zz-brand-c.html".to_string()),
            "{old}"
        );
    }
}

/// Going back to an address the brand used before switches off the redirect that would hide it — no loop.
#[laravel::test(app = create)]
async fn going_back_to_an_old_alias_never_loops(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(BRANDS)
        .acting_as(&owner)
        .json(brand("ZZ Loop", "zz-loop-a"))
        .await
        .assert_redirect();
    let id = brand_id("zz-loop-a").await;
    app.post(format!("{BRANDS}/{id}"))
        .acting_as(&owner)
        .json(brand("ZZ Loop", "zz-loop-b"))
        .await
        .assert_redirect();
    app.post(format!("{BRANDS}/{id}"))
        .acting_as(&owner)
        .json(brand("ZZ Loop", "zz-loop-a"))
        .await
        .assert_redirect();

    assert_eq!(
        redirect_from("/brand/zz-loop-a.html").await.map(|row| row.1),
        Some(0),
        "the hiding redirect is off"
    );
    assert_eq!(
        redirect_from("/brand/zz-loop-b.html").await.map(|row| (row.0, row.1)),
        Some(("/brand/zz-loop-a.html".to_string(), 1))
    );
    let looping = db::query!("SELECT COUNT(*) FROM gp247_front_redirects WHERE status = 1 AND \"from\" = \"to\"")
        .select_as::<i64>()
        .await
        .expect("count");
    assert_eq!(looping, [0]);
}

/// With the automatic redirect switched off, renaming writes no redirect.
#[laravel::test(app = create)]
async fn no_redirect_is_written_when_the_owner_switched_it_off(app: Application) {
    assert_test_database().await;
    setting("seo.auto_redirect_alias", "0").await;
    let owner = owner().await;
    app.post(BRANDS)
        .acting_as(&owner)
        .json(brand("ZZ Off", "zz-off-a"))
        .await
        .assert_redirect();
    let id = brand_id("zz-off-a").await;
    app.post(format!("{BRANDS}/{id}"))
        .acting_as(&owner)
        .json(brand("ZZ Off", "zz-off-b"))
        .await
        .assert_redirect();
    assert_eq!(redirect_from("/brand/zz-off-a.html").await, None);
}

/// The SEO panel is saved with the brand, a bad canonical is refused on its own field, an emptied panel leaves no
/// row, and deleting the brand removes its SEO.
#[laravel::test(app = create)]
async fn the_seo_panel_is_saved_with_the_brand_and_removed_with_it(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let with_seo = |alias: &str, seo: Value| {
        let mut form = brand("ZZ Panel", alias);
        form["seo"] = seo;
        form
    };
    let bad = json!({ "noindex": true, "desc": [{ "lang": "en", "title": "T", "canonical": "/relative" }] });
    app.post(BRANDS)
        .acting_as(&owner)
        .json(with_seo("zz-panel", bad))
        .await
        .assert_invalid(&["seo.desc.en.canonical"]);

    let good = json!({ "noindex": true, "og_image": "/data/brand/share.png",
        "desc": [{ "lang": "en", "title": "Typed Brand Title", "description": "Typed", "canonical": "https://shop.test/b" }] });
    app.post(BRANDS)
        .acting_as(&owner)
        .json(with_seo("zz-panel", good))
        .await
        .assert_redirect();
    let id = brand_id("zz-panel").await;
    let saved = db::query!(
        "SELECT m.noindex::int4, d.title FROM gp247_front_seo_meta m
         JOIN gp247_front_seo_meta_description d ON d.seo_meta_id = m.id AND d.lang = 'en'
         WHERE m.type = 'brand' AND m.content_id = {id}"
    )
    .select_as::<(i32, Option<String>)>()
    .await
    .expect("read seo");
    assert_eq!(saved, [(1, Some("Typed Brand Title".to_string()))]);

    let emptied =
        json!({ "noindex": false, "desc": [{ "lang": "en", "title": " ", "description": "", "canonical": "" }] });
    app.post(format!("{BRANDS}/{id}"))
        .acting_as(&owner)
        .json(with_seo("zz-panel", emptied))
        .await
        .assert_redirect();
    let rows = db::query!("SELECT COUNT(*) FROM gp247_front_seo_meta WHERE type = 'brand' AND content_id = {id}")
        .select_as::<i64>()
        .await
        .expect("count");
    assert_eq!(rows, [0], "an emptied panel leaves no row");

    app.post(format!("{BRANDS}/{id}"))
        .acting_as(&owner)
        .json(with_seo("zz-panel", json!({ "nofollow": true })))
        .await
        .assert_redirect();
    app.post(format!("{BRANDS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id.clone()] }))
        .await
        .assert_redirect();
    let rows = db::query!("SELECT COUNT(*) FROM gp247_front_seo_meta WHERE type = 'brand' AND content_id = {id}")
        .select_as::<i64>()
        .await
        .expect("count");
    assert_eq!(rows, [0], "deleting the brand removes its SEO");
}
