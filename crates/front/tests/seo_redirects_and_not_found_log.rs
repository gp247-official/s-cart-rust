//! Feature-Test: redirects sending visitors from old addresses and the log of addresses that answered 404.
// @aidlc-unit seo
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-not-found-log
// @aidlc-adr ADR-seo-redirect-and-not-found

mod support;

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use gp247_front::seo::application::redirects::RedirectDirectory;
use laravel::db;
use laravel::testing::prelude::*;
use support::{insert_store, use_template};

const OTHER_STORE: &str = "STO-01JSEO0000000000000000000B";

/// Adds a redirect of `store`.
async fn redirect(store: &str, from: &str, to: &str, code: i32, status: i32) {
    db::query!(
        "INSERT INTO gp247_front_redirects (\"from\", \"to\", code, store_id, status, source)
         VALUES ({from}, {to}, {code}, {store}, {status}, 'manual')"
    )
    .insert()
    .await
    .expect("insert redirect");
    // WHY: redirect writes announce themselves so the in-memory map is read again (as the redirect service does).
    if let Ok(store) = StoreId::parse(store) {
        laravel::resolve::<RedirectDirectory>()
            .await
            .expect("redirect directory")
            .changed(&store)
            .await;
    }
}

/// Switches the 404 log of the root store on or off.
async fn log_404(on: bool) {
    let value = if on { "1" } else { "0" };
    db::query!("DELETE FROM gp247_admin_config WHERE key = 'seo.log_404' AND store_id = '1'")
        .update()
        .await
        .expect("config");
    db::query!(
        "INSERT INTO gp247_admin_config (code, key, value, security, store_id)
         VALUES ('seo_not_found', 'seo.log_404', {value}, 0, '1')"
    )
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

/// `(hits, referer)` of the logged path.
async fn logged(path: &str) -> Option<(i32, Option<String>)> {
    db::query!("SELECT hits, referer FROM gp247_front_not_found_log WHERE store_id = '1' AND path = {path}")
        .select_as::<(i32, Option<String>)>()
        .await
        .expect("read log")
        .into_iter()
        .next()
}

/// An active redirect sends the visitor to the new address, even from an address no page ever had, with the
/// status the administrator chose.
#[laravel::test(app = support::create)]
async fn an_active_redirect_sends_visitors_to_the_new_address(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    redirect("1", "/old-shop/item-42.html", "/new-item.html", 301, 1).await;
    redirect("1", "/promo", "https://partner.example.test/sale", 302, 1).await;
    app.get("/old-shop/item-42.html")
        .await
        .assert_moved_permanently()
        .assert_redirect_to("/new-item.html");
    app.get("/old-shop/item-42.html/")
        .await
        .assert_redirect_to("/new-item.html");
    app.get("/promo")
        .await
        .assert_status(302)
        .assert_redirect_to("https://partner.example.test/sale");
}

/// A switched-off redirect and a redirect of another store are not followed.
#[laravel::test(app = support::create)]
async fn inactive_redirects_and_those_of_other_stores_are_not_followed(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    insert_store(OTHER_STORE, "zz-other-b", "other-b-zz.example.com", "").await;
    redirect("1", "/off-zz", "/somewhere", 301, 0).await;
    redirect(OTHER_STORE, "/foreign-zz", "/somewhere", 301, 1).await;
    app.get("/off-zz").await.assert_status(404);
    app.get("/foreign-zz").await.assert_status(404);
}

/// With the log on, an address answering 404 is counted once per path with its last referrer stripped of query.
#[laravel::test(app = support::create)]
async fn not_found_addresses_are_counted_when_the_log_is_on(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    log_404(true).await;
    app.get("/gone-zz.html?utm_source=x").await.assert_status(404);
    app.get("/gone-zz.html")
        .header("referer", "https://ref.example.test/search?q=private&email=a@b.test")
        .await
        .assert_status(404);
    assert_eq!(
        logged("/gone-zz.html").await,
        Some((2, Some("https://ref.example.test/search".to_string())))
    );
}

/// With the log off nothing is recorded; assets, probes and redirected addresses are never recorded.
#[laravel::test(app = support::create)]
async fn nothing_is_logged_when_off_nor_for_assets_probes_and_redirects(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    app.get("/quiet-zz.html").await.assert_status(404);
    assert_eq!(logged("/quiet-zz.html").await, None);
    log_404(true).await;
    redirect("1", "/moved-zz", "/", 301, 1).await;
    app.get("/moved-zz").await.assert_moved_permanently();
    app.get("/missing-zz.jpg").await.assert_status(404);
    app.get("/wp-login-zz.php").await.assert_status(404);
    for path in ["/moved-zz", "/missing-zz.jpg", "/wp-login-zz.php"] {
        assert_eq!(logged(path).await, None, "{path}");
    }
}

/// The log keeps at most a thousand addresses per store: a new one pushes out the one seen longest ago.
#[laravel::test(app = support::create)]
async fn the_log_keeps_only_the_most_recent_thousand_addresses(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    log_404(true).await;
    db::query!(
        "INSERT INTO gp247_front_not_found_log (store_id, path, path_hash, hits, first_seen_at, last_seen_at)
         SELECT '1', '/old-zz-' || g, lpad(g::text, 40, '0'), 1, CURRENT_TIMESTAMP - (g || ' minutes')::interval,
                CURRENT_TIMESTAMP - (g || ' minutes')::interval
         FROM generate_series(1, 1000) AS g"
    )
    .insert()
    .await
    .expect("fill the log");
    app.get("/one-more-zz.html").await.assert_status(404);
    let rows = db::query!("SELECT COUNT(*) FROM gp247_front_not_found_log WHERE store_id = '1'")
        .scalar::<i64>()
        .await
        .expect("count log rows");
    assert_eq!(rows, Some(1000));
    assert!(logged("/one-more-zz.html").await.is_some());
    assert_eq!(logged("/old-zz-1000").await, None);
    assert!(logged("/old-zz-999").await.is_some());
}
