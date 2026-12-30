//! Fixtures of the SEO Feature-Tests: the root store on `localhost`, CMS pages, content SEO rows, redirects and
//! 404 log rows written straight to the guarded test database (rolled back with the test).
// @aidlc-unit seo
// @aidlc-story US-SEO-004

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use gp247_front::seo::application::redirects::RedirectDirectory;
use laravel::db;

/// The root store answering on `localhost` with the built-in template.
pub async fn root_store() {
    gp247_core::testing::assert_test_database().await;
    super::use_template("").await;
}

/// Adds a CMS page of the root store with its English text; `status` 1 = shown.
pub async fn page(id: &str, alias: &str, title: &str, description: &str, status: i32) {
    db::query!(
        "INSERT INTO gp247_front_page (id, image, alias, status, store_id, updated_at)
         VALUES ({id}, '/data/page/a.jpg', {alias}, {status}, '1', '2026-12-01 10:00:00')"
    )
    .insert()
    .await
    .expect("insert page");
    db::query!(
        "INSERT INTO gp247_front_page_description (page_id, lang, name, keyword, description, content)
         VALUES ({id}, 'en', {title}, '', {description}, '<p>Hello</p>')"
    )
    .insert()
    .await
    .expect("insert page text");
}

/// Sets the SEO row of content `id` of `kind` with its English texts; returns the row id.
pub async fn seo_meta(kind: &str, id: &str, noindex: i32, title: &str, canonical: &str) -> i64 {
    let rows = db::query!(
        "INSERT INTO gp247_front_seo_meta (type, content_id, noindex, nofollow) VALUES ({kind}, {id}, {noindex}, 0)
         RETURNING id"
    )
    .select_as::<i64>()
    .await
    .expect("insert seo meta");
    let meta = rows[0];
    db::query!(
        "INSERT INTO gp247_front_seo_meta_description (seo_meta_id, lang, title, canonical)
         VALUES ({meta}, 'en', {title}, {canonical})"
    )
    .insert()
    .await
    .expect("insert seo text");
    meta
}

/// Number of SEO rows of content `id` of `kind`.
pub async fn seo_rows(kind: &str, id: &str) -> i64 {
    db::query!("SELECT COUNT(*) FROM gp247_front_seo_meta WHERE type = {kind} AND content_id = {id}")
        .scalar::<i64>()
        .await
        .expect("count seo rows")
        .unwrap_or(0)
}

/// Adds a redirect of the root store and tells the in-memory map, as the redirect service does.
pub async fn redirect(from: &str, to: &str, status: i32, source: &str) -> i64 {
    let rows = db::query!(
        "INSERT INTO gp247_front_redirects (\"from\", \"to\", code, store_id, status, source)
         VALUES ({from}, {to}, 301, '1', {status}, {source}) RETURNING id::int8"
    )
    .select_as::<i64>()
    .await
    .expect("insert redirect");
    laravel::resolve::<RedirectDirectory>()
        .await
        .expect("redirect directory")
        .changed(&StoreId::root())
        .await;
    rows[0]
}

/// `(to, code, status, source)` of the root store's redirect starting at `from`.
pub async fn redirect_from(from: &str) -> Option<(String, i32, i32, String)> {
    db::query!(
        "SELECT \"to\", code::int4, status::int4, source FROM gp247_front_redirects
         WHERE store_id = '1' AND \"from\" = {from}"
    )
    .select_as::<(String, i32, i32, String)>()
    .await
    .expect("read redirect")
    .into_iter()
    .next()
}

/// Adds a 404 log row of the root store seen now.
pub async fn not_found(path: &str, hits: i32) -> i64 {
    let rows = db::query!(
        "INSERT INTO gp247_front_not_found_log (store_id, path, path_hash, hits, first_seen_at, last_seen_at)
         VALUES ('1', {path}, left(encode(sha256({path}::bytea), 'hex'), 40), {hits}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
         RETURNING id::int8"
    )
    .select_as::<i64>()
    .await
    .expect("insert 404 row");
    rows[0]
}

/// Sets setting `key` of the root store (as a settings screen does) and drops the cached configuration.
pub async fn setting(code: &str, key: &str, value: &str) {
    db::query!("DELETE FROM gp247_admin_config WHERE key = {key} AND store_id = '1'")
        .update()
        .await
        .expect("config");
    db::query!(
        "INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ({code}, {key}, {value}, 0, '1')"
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

/// Value of setting `key` of the root store.
pub async fn setting_value(key: &str) -> Option<String> {
    db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = '1'")
        .select_as::<Option<String>>()
        .await
        .expect("read config")
        .into_iter()
        .next()
        .flatten()
}
