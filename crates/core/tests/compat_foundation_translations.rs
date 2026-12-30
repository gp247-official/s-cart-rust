//! Feature-Test: default languages (en, vi, ja) are seeded without touching admin edits, untranslated labels
//! fall back to English and labels are stored as typed, escaped once on the page.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-language-fallback-en
// @aidlc-story US-CMP-japanese-default-locale
// @aidlc-story US-CMP-language-rows-via-seeder
// @aidlc-story US-CMP-text-stored-as-typed
// @aidlc-story US-CMP-text-single-encoding
// @aidlc-adr ADR-compat-foundation-db-backed-translation

mod support;

use gp247_core::compat_foundation::infrastructure::translations::{
    CoreTranslations, SeedReport, TRANSLATIONS_TICK, seed_languages, set_current_locale,
};
use gp247_core::kernel::Locale;
use laravel::db;
use laravel::prelude::{data, view};
use laravel::testing::prelude::*;

/// Rows of an embedded seed file, counted the same way the seeder reads it.
fn seed_rows(json: &str) -> u64 {
    serde_json::from_str::<Vec<serde_json::Value>>(json)
        .expect("valid seed")
        .len() as u64
}

/// Default languages and translations shipped in the crate.
fn default_seed() -> SeedReport {
    SeedReport {
        languages: seed_rows(include_str!("../resources/seed/admin_languages.json")),
        translations: seed_rows(include_str!("../resources/seed/languages.json"))
            + seed_rows(include_str!("../resources/seed/admin_shell_languages.json"))
            + seed_rows(include_str!("../resources/seed/plugin_manager_languages.json")),
    }
}

/// Application whose processes re-check the translation version on every request.
fn always_checking() -> Application {
    support::configure()
        .with_env("GP247_CONFIG_CHECK_INTERVAL_MS", "0")
        .create()
}

/// Inserts a translation row (rolled back with the test) and announces it, as the admin screen does after a save.
async fn insert_label(locale: &str, key: &str, text: &str) {
    db::query!(
        "INSERT INTO gp247_languages (code, text, position, location) VALUES ({key}, {text}, 'gp247_test', {locale})"
    )
    .insert()
    .await
    .expect("insert translation");
    announce().await;
}

/// Tells every process that translations changed.
async fn announce() {
    laravel::resolve::<CoreTranslations>()
        .await
        .unwrap()
        .invalidate()
        .await
        .unwrap();
}

/// Stored text of a translation row.
async fn stored_label(locale: &str, key: &str) -> Option<String> {
    db::query!("SELECT text FROM gp247_languages WHERE code = {key} AND location = {locale}")
        .scalar::<String>()
        .await
        .expect("select translation")
}

/// Body of the label probe page.
async fn page(app: &Application, locale: &str, key: &str, name: &str) -> String {
    app.get(format!("{}/{locale}/{key}/{name}", support::LABEL_PROBE))
        .await
        .assert_ok()
        .text()
}

/// Running the language seeder again adds only what is missing and keeps every translation an admin edited.
#[laravel::test(app = support::create)]
async fn reseeding_languages_adds_only_missing_rows_and_keeps_admin_edits(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let expected = default_seed();
    assert_eq!(
        (expected.languages, expected.translations > 0),
        (3, true),
        "en, vi, ja with labels"
    );
    assert_eq!(seed_languages().await.unwrap(), expected);

    db::query!(
        "UPDATE gp247_languages SET text = 'ご挨拶（編集済み）' WHERE code = 'about.page_title' AND location = 'ja'"
    )
    .update()
    .await
    .unwrap();
    db::query!("DELETE FROM gp247_languages WHERE code = 'action.action_confirm' AND location = 'en'")
        .update()
        .await
        .unwrap();
    db::query!("DELETE FROM gp247_admin_language WHERE code = 'ja'")
        .update()
        .await
        .unwrap();

    assert_eq!(
        seed_languages().await.unwrap(),
        SeedReport {
            languages: 0,
            translations: 1
        },
        "only the deleted label comes back"
    );
    assert_eq!(
        stored_label("ja", "about.page_title").await.as_deref(),
        Some("ご挨拶（編集済み）")
    );
    let ja_language = db::query!("SELECT count(*)::int8 FROM gp247_admin_language WHERE code = 'ja'")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(ja_language, Some(0), "a language the owner deleted is not re-created");
}

/// A fresh install offers Japanese, switched on, with a translation for every English label.
#[laravel::test(app = support::create)]
async fn japanese_is_in_the_default_language_set_with_every_english_label(app: Application) {
    gp247_core::testing::assert_test_database().await;
    app.command("gp247:seed-languages")
        .await
        .assert_exit_code(0)
        .assert_error_output_contains("Added 3 language(s)");
    let ja: Option<(i16, i32, String)> =
        db::query!("SELECT status, sort, icon FROM gp247_admin_language WHERE code = 'ja'")
            .select_one_as()
            .await
            .unwrap();
    assert_eq!(ja, Some((1, 3, "/GP247/Core/language/flag_jp.png".to_string())));
    let missing_ja = db::query!(
        "SELECT count(*)::int8 FROM gp247_languages en
         WHERE en.location = 'en'
           AND NOT EXISTS (SELECT 1 FROM gp247_languages ja WHERE ja.location = 'ja' AND ja.code = en.code)"
    )
    .scalar::<i64>()
    .await
    .unwrap();
    assert_eq!(missing_ja, Some(0));
}

/// A label not yet translated to Japanese (missing or blank) shows the English text with its placeholders filled.
#[laravel::test(app = always_checking)]
async fn an_untranslated_label_shows_the_english_text_with_its_placeholders(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_label("en", "gp247_test.greeting", "Hello :name").await;
    insert_label("en", "gp247_test.empty", "Your cart is empty").await;
    insert_label("ja", "gp247_test.empty", "").await;
    insert_label("ja", "gp247_test.bye", "さようなら :Name").await;

    assert_eq!(
        page(&app, "ja", "gp247_test.greeting", "ana").await.trim(),
        "[Hello ana]"
    );
    assert_eq!(
        page(&app, "ja", "gp247_test.empty", "ana").await.trim(),
        "[Your cart is empty]"
    );
    assert_eq!(
        page(&app, "ja", "gp247_test.bye", "ana").await.trim(),
        "[さようなら Ana]"
    );
    assert_eq!(
        page(&app, "ja", "gp247_test.nowhere", "ana").await.trim(),
        "[gp247_test.nowhere]"
    );
}

/// A label keeps exactly the characters the admin typed; the page encodes them once.
#[laravel::test(app = always_checking)]
async fn a_label_is_stored_as_typed_and_encoded_once_on_the_page(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_label("en", "gp247_test.title", "Cron & Queue (Free & Pro) <b>").await;
    assert_eq!(
        stored_label("en", "gp247_test.title").await.as_deref(),
        Some("Cron & Queue (Free & Pro) <b>")
    );
    let body = page(&app, "en", "gp247_test.title", "ana").await;
    assert_eq!(body.trim(), "[Cron &amp; Queue (Free &amp; Pro) &lt;b&gt;]");
}

/// A value put into a label placeholder, such as a customer's name, is encoded on the page, never run as markup.
#[laravel::test(app = always_checking)]
async fn a_placeholder_value_is_encoded_on_the_page(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_label("en", "gp247_test.welcome", "Welcome :name").await;
    let body = page(&app, "en", "gp247_test.welcome", "%3Cscript%3Ealert(1)%3C%2Fscript%3E").await;
    assert_eq!(body.trim(), "[Welcome &lt;script&gt;alert(1)&lt;/script&gt;]");
}

/// An admin's translation edit reaches pages already served from the memo once the edit is announced.
#[laravel::test(app = always_checking)]
async fn a_translation_edit_reaches_pages_once_announced(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_label("en", "gp247_test.cta", "Buy now").await;
    assert_eq!(page(&app, "en", "gp247_test.cta", "ana").await.trim(), "[Buy now]");
    db::query!("UPDATE gp247_languages SET text = 'Order today' WHERE code = 'gp247_test.cta'")
        .update()
        .await
        .unwrap();
    assert_eq!(
        page(&app, "en", "gp247_test.cta", "ana").await.trim(),
        "[Buy now]",
        "served from the memo until announced"
    );
    announce().await;
    assert_eq!(page(&app, "en", "gp247_test.cta", "ana").await.trim(), "[Order today]");
}

/// A label rendered outside any request, as in a mail a queue worker sends, shows an admin's edit once the
/// worker's refresh tick ran.
#[laravel::test(app = always_checking)]
async fn a_label_rendered_outside_a_request_shows_an_edit_after_the_refresh_tick(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_label("vi", "gp247_test.mail_subject", "Đơn hàng :name đã được xác nhận").await;
    set_current_locale(&Locale::parse("vi").unwrap());
    let (key, name) = ("gp247_test.mail_subject", "#42");
    let render = || view("gp247_test::label", data! { key, name }).render().unwrap();
    assert_eq!(
        render().as_str().trim(),
        "[gp247_test.mail_subject]",
        "loaded at start, before the edit"
    );

    app.tick(TRANSLATIONS_TICK).await.unwrap();
    assert_eq!(render().as_str().trim(), "[Đơn hàng #42 đã được xác nhận]");
}

/// The server of a new site: what it shares with the other processes is in the database, as in the Compose stack.
fn new_site() -> Application {
    support::install::server().with_env("CACHE_STORE", "database").create()
}

/// Before a site is installed there is no table to read: its server waits without filling the log with errors.
#[laravel::test(app = new_site)]
async fn a_site_that_is_not_installed_yet_does_not_log_an_error_every_second(app: Application) {
    support::install::empty_database().await;
    let logs = support::online_market::capture_logs();
    app.tick(TRANSLATIONS_TICK).await.unwrap();
    assert!(!logs.text().contains("unavailable"), "{}", logs.text());
}
