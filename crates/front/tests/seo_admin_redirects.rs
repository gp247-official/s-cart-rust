//! Feature-Test: the "Redirect 301" and "404 log" screens — an administrator adds, changes and removes redirects
//! that visitors then follow, unsafe or conflicting redirects are refused, and the addresses visitors did not find
//! are listed with a shortcut to redirect them.
// @aidlc-unit seo
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-not-found-log
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-adr ADR-seo-redirect-and-not-found

mod support;

use gp247_core::CoreServiceProvider;
use gp247_core::kernel::StoreId;
use gp247_core::testing::lost_connection::lose_connection_on_insert;
use gp247_core::testing::{ConcurrentDatabase, guarded_concurrent_application};
use gp247_front::FrontServiceProvider;
use gp247_front::seo::application::redirects::{ManualRedirect, save_manual};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, assert_front_page, create, owner};
use support::seo::{not_found, redirect, redirect_from, root_store, setting_value};

/// Id of the root store's redirect starting at `from`.
async fn redirect_id(from: &str) -> i64 {
    db::query!("SELECT id::int8 FROM gp247_front_redirects WHERE store_id = '1' AND \"from\" = {from}")
        .select_as::<i64>()
        .await
        .expect("read redirect")
        .into_iter()
        .next()
        .expect("redirect exists")
}

/// A redirect added on the screen sends visitors of the old address to the new one at once; changing it changes
/// where they go, switching it off stops it, and deleting it removes it.
#[laravel::test(app = create)]
async fn an_administrator_manages_the_redirects_visitors_follow(app: Application) {
    root_store().await;
    let owner = owner().await;
    app.post(format!("{ADMIN}/seo_redirect"))
        .acting_as(&owner)
        .json(json!({ "from": "/old-zz.html", "to": "/new-zz.html", "code": 301, "status": true }))
        .await
        .assert_redirect();
    assert_eq!(
        redirect_from("/old-zz.html").await,
        Some(("/new-zz.html".to_string(), 301, 1, "manual".to_string()))
    );
    app.get("/old-zz.html")
        .await
        .assert_moved_permanently()
        .assert_redirect_to("/new-zz.html");

    let id = redirect_id("/old-zz.html").await;
    let screen = app
        .get(format!("{ADMIN}/seo_redirect?edit={id}&q=old-zz"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&screen, "front::seo/Redirects");
    screen
        .equals("total", 1)
        .equals("rows.0.from", "/old-zz.html")
        .equals("editing.to", "/new-zz.html")
        .equals("editMissing", false);

    app.post(format!("{ADMIN}/seo_redirect/{id}"))
        .acting_as(&owner)
        .json(json!({ "from": "/old-zz.html", "to": "https://elsewhere.example/landing", "code": 302, "status": true }))
        .await
        .assert_redirect();
    app.get("/old-zz.html")
        .await
        .assert_status(302)
        .assert_redirect_to("https://elsewhere.example/landing");

    app.post(format!("{ADMIN}/seo_redirect/{id}"))
        .acting_as(&owner)
        .json(json!({ "from": "/old-zz.html", "to": "/new-zz.html", "code": 301, "status": false }))
        .await
        .assert_redirect();
    app.get("/old-zz.html").await.assert_status(404);

    app.post(format!("{ADMIN}/seo_redirect/delete"))
        .acting_as(&owner)
        .json(json!({ "id": id }))
        .await
        .assert_redirect();
    assert_eq!(redirect_from("/old-zz.html").await, None);
}

/// A redirect is refused on the field at fault: an old address outside the site, a target that is not an address,
/// an address redirecting to itself, an unknown code, and an old address that already has a redirect.
#[laravel::test(app = create)]
async fn unsafe_or_conflicting_redirects_are_refused(app: Application) {
    root_store().await;
    let owner = owner().await;
    redirect("/taken-zz", "/somewhere-zz", 1, "manual").await;
    for (form, field) in [
        (
            json!({ "from": "https://other.example/x", "to": "/a-zz", "code": 301 }),
            "from",
        ),
        (json!({ "from": "", "to": "/a-zz", "code": 301 }), "from"),
        // Short as typed, too long once percent-encoded for storage.
        (
            json!({ "from": format!("/{}", "あ".repeat(100)), "to": "/a-zz", "code": 301 }),
            "from",
        ),
        (
            json!({ "from": "/b-zz", "to": "javascript:alert(1)", "code": 301 }),
            "to",
        ),
        (json!({ "from": "/b-zz", "to": "//evil.example/x", "code": 301 }), "to"),
        (json!({ "from": "/same-zz", "to": "/same-zz", "code": 301 }), "to"),
        (json!({ "from": "/c-zz", "to": "/d-zz", "code": 307 }), "code"),
        (json!({ "from": "/taken-zz", "to": "/e-zz", "code": 301 }), "from"),
    ] {
        app.post(format!("{ADMIN}/seo_redirect"))
            .acting_as(&owner)
            .json(form.clone())
            .await
            .assert_invalid(&[field]);
    }
    let count = db::query!("SELECT COUNT(*) FROM gp247_front_redirects WHERE store_id = '1'")
        .scalar::<i64>()
        .await
        .expect("count redirects");
    assert_eq!(count, Some(1));
}

/// A redirect of another store can be neither opened nor changed nor deleted from this store's screen.
#[laravel::test(app = create)]
async fn redirects_of_another_store_are_out_of_reach(app: Application) {
    root_store().await;
    let owner = owner().await;
    support::insert_store("STO-01JSEO0000000000000000000B", "zz-b", "b-zz.example.com", "").await;
    let foreign = db::query!(
        "INSERT INTO gp247_front_redirects (\"from\", \"to\", code, store_id, status, source)
         VALUES ('/foreign-zz', '/target-zz', 301, 'STO-01JSEO0000000000000000000B', 1, 'manual') RETURNING id::int8"
    )
    .select_as::<i64>()
    .await
    .expect("insert foreign redirect")[0];
    app.get(format!("{ADMIN}/seo_redirect?edit={foreign}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("editMissing", true)
        .equals("total", 0);
    app.post(format!("{ADMIN}/seo_redirect/{foreign}"))
        .acting_as(&owner)
        .json(json!({ "from": "/foreign-zz", "to": "/hijacked-zz", "code": 301, "status": true }))
        .await
        .assert_not_found();
    app.post(format!("{ADMIN}/seo_redirect/delete"))
        .acting_as(&owner)
        .json(json!({ "id": foreign }))
        .await
        .assert_redirect();
    let to = db::query!("SELECT \"to\" FROM gp247_front_redirects WHERE id = {foreign}")
        .select_as::<String>()
        .await
        .expect("read foreign redirect");
    assert_eq!(to, ["/target-zz"]);
}

/// The switch of automatic redirects is kept per store.
#[laravel::test(app = create)]
async fn the_automatic_redirect_switch_is_saved(app: Application) {
    root_store().await;
    let owner = owner().await;
    app.get(format!("{ADMIN}/seo_redirect"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("autoRedirect", true);
    app.post(format!("{ADMIN}/seo_redirect/auto"))
        .acting_as(&owner)
        .json(json!({ "enabled": false }))
        .await
        .assert_redirect();
    app.get(format!("{ADMIN}/seo_redirect"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("autoRedirect", false);
}

/// The 404 log lists the addresses visitors did not find, most asked first; one opens the redirect form with the
/// address filled in, and rows are deleted one by one or all at once.
#[laravel::test(app = create)]
async fn the_404_log_lists_missing_addresses_and_leads_to_a_redirect(app: Application) {
    root_store().await;
    let owner = owner().await;
    let rare = not_found("/rare-zz", 2).await;
    not_found("/often-zz", 9).await;
    let screen = app
        .get(format!("{ADMIN}/seo_not_found"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&screen, "front::seo/NotFoundLog");
    screen
        .equals("total", 2)
        .equals("rows.0.path", "/often-zz")
        .equals("rows.0.hits", 9)
        .equals("enabled", false)
        .equals("sort", "hits");
    app.get(format!("{ADMIN}/seo_not_found?q=rare&sort=last"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("total", 1)
        .equals("rows.0.path", "/rare-zz")
        .equals("sort", "last");

    // The shortcut of a row: the redirect form opens with the address; an address outside the site is dropped.
    app.get(format!("{ADMIN}/seo_redirect?from=/often-zz"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("prefillFrom", "/often-zz");
    app.get(format!("{ADMIN}/seo_redirect?from=//evil.example"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("prefillFrom", serde_json::Value::Null);

    app.post(format!("{ADMIN}/seo_not_found/switch"))
        .acting_as(&owner)
        .json(json!({ "enabled": true }))
        .await
        .assert_redirect();
    assert_eq!(setting_value("seo.log_404").await.as_deref(), Some("1"));
    app.get("/never-there-zz.html").await.assert_status(404);

    app.post(format!("{ADMIN}/seo_not_found/delete"))
        .acting_as(&owner)
        .json(json!({ "id": rare }))
        .await
        .assert_redirect();
    app.get(format!("{ADMIN}/seo_not_found"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("total", 2)
        .equals("enabled", true);
    app.post(format!("{ADMIN}/seo_not_found/delete"))
        .acting_as(&owner)
        .json(json!({ "all": true }))
        .await
        .assert_redirect();
    app.get(format!("{ADMIN}/seo_not_found"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("total", 0);
}

/// The core and the front on the database for tests that need real commits.
fn create_concurrent() -> Application {
    let builder = Application::configure().with_providers(|providers| {
        providers.add(CoreServiceProvider);
        providers.add(FrontServiceProvider);
    });
    guarded_concurrent_application(builder, env!("CARGO_MANIFEST_DIR")).create()
}

/// A redirect whose write loses the database connection is refused, not written twice: the second row would make the
/// screen call the address taken at every later change.
#[laravel::test(app = create_concurrent)]
async fn a_redirect_is_not_added_twice_when_the_database_connection_is_lost(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let take = async || {
        db::query!("DELETE FROM gp247_front_redirects WHERE store_id = '1' AND \"from\" = '/cut-off.html'")
            .delete()
            .await
            .expect("remove the redirects of the run")
    };
    take().await;
    let typed = ManualRedirect {
        from: "/cut-off.html".into(),
        to: "/new.html".into(),
        code: 301,
        active: true,
    };
    let lost = lose_connection_on_insert("gp247_front_redirects", async || {
        save_manual(&StoreId::root(), None, &typed).await
    })
    .await;
    let rows = take().await;
    assert!(lost.answer.is_err(), "{:?}", lost.answer);
    assert_eq!((lost.attempts, rows), (1, 0));
}
