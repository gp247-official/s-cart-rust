//! Feature-Test: what the storefront parts of a declarative plugin can use — the settings its own form saves, per store,
//! never a secret one, and the files in its `public/` — and that both stop with the plugin.
// @aidlc-unit plugin-manager
// @aidlc-unit frontend-template-dev
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-PLG-per-store-plugin-config
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

mod support;

use std::fs;

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{install_and_activate, lifecycle, scratch_dir};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::{insert_block, insert_store, install, use_template};

const PLUGINS: ExtensionGroup = ExtensionGroup::Plugins;
/// A second store of the site.
const SECOND: &str = "STO-01JPARTS000000000000000002";
/// What the notice shows of its settings.
const NOTICE: &str = r#"<p class="notice">[{{ plugin.config.text }}][{{ plugin.config.body_html }}][{{ plugin.config.times + 1 }}]{% if plugin.config.big %}big{% else %}small{% endif %}[{{ plugin.config.tone }}][{{ plugin.config.site }}]{{ plugin.key }}@{{ plugin.version }}</p>"#;

/// Test application with a secret key, so secret settings can be stored.
fn create() -> Application {
    let key = laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm);
    support::configure().with_env("GP247_SECRET_KEY", key).create()
}

/// Installs plugin `key` whose block `notice_<key>` is `block`, with the files `public`, and places the block on every
/// page of the `Mini` template.
async fn notice_plugin(key: &str, block: &str, public: &[(&str, &str)]) {
    let dir = scratch_dir("gp247-front-notices").join(key);
    let view = format!("notice_{}", key.to_ascii_lowercase());
    let write = |path: String, content: &str| {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().expect("folder")).expect("create folder");
        fs::write(file, content).expect("write file");
    };
    write(format!("views/blocks/{view}.html"), block);
    for (path, content) in public {
        write(format!("public/{path}"), content);
    }
    let label = |name: &str| format!("ext.{key}.{name}");
    let manifest = json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "declarative", "configGroup": "Plugins",
        "configKey": key, "configCode": "Other", "name": key, "version": "1.0", "storeScope": "store",
        "permissions": ["storefront.blocks", "admin.config"],
        "admin": { "config": { "sections": [{ "id": "main", "title": label("title"), "fields": [
            { "key": "text", "label": label("text"), "type": "text", "default": "Hello" },
            { "key": "body_html", "label": label("body"), "type": "textarea", "default": "<b>none</b>" },
            { "key": "times", "label": label("times"), "type": "number", "default": 2 },
            { "key": "big", "label": label("big"), "type": "bool", "default": false },
            { "key": "tone", "label": label("tone"), "type": "select", "default": "calm", "options": [
                { "value": "calm", "label": label("calm") }, { "value": "loud", "label": label("loud") }
            ] },
            { "key": "site", "label": label("site"), "type": "text", "default": "everywhere", "scope": "global" },
            { "key": "token", "label": label("token"), "type": "secret" }
        ] }] } }
    });
    write("gp247.json".into(), &manifest.to_string());
    install_and_activate(&dir).await.expect("install the plugin");
    insert_block("Mini", [&view, &view, "top", "*", "view", &view], 1).await;
}

/// Saves setting `key` of `store` as the plugin's form does.
async fn save(store: &str, key: &str, value: &str, secret: bool) {
    let repository = laravel::resolve::<CoreConfigRepository>().await.expect("configuration");
    let value = if secret {
        repository.seal(value).expect("seal")
    } else {
        value.to_string()
    };
    let security = i32::from(secret);
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id, security)
           VALUES ('Plugins', 'Notice_config', {key}, {value}, {store}, {security})"#
    )
    .insert()
    .await
    .expect("save setting");
    let store = StoreId::parse(store).expect("store");
    repository.invalidate(&store).await.expect("announce");
}

/// The home page of the store answering on `host`.
async fn home(app: &Application, host: &str) -> String {
    let page = app.get(format!("http://{host}/__theme/F01")).await;
    page.assert_ok();
    page.text()
}

/// Before anything is saved a part shows the defaults of the manifest, each with the type it was declared with.
#[laravel::test(app = create)]
async fn a_part_shows_the_defaults_until_something_is_saved(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    notice_plugin("Notice", NOTICE, &[]).await;
    let html = home(&app, "localhost").await;
    assert!(
        html.contains("[Hello][&lt;b&gt;none&lt;/b&gt;][3]small[calm][everywhere]Notice@1.0"),
        "{html}"
    );
}

/// What a store saved shows in that store only; a setting shared by the site shows in every store; markup typed into a
/// setting is printed as text, whatever the setting is called.
#[laravel::test(app = create)]
async fn a_part_shows_what_its_store_saved(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    insert_store(SECOND, "second", "second.example.com", "Mini").await;
    notice_plugin("Notice", NOTICE, &[]).await;
    db::query!(
        "INSERT INTO gp247_front_layout_block (id, name, position, page, type, text, status, sort, store_id, template)
         VALUES ('second', 'second', 'top', '*', 'view', 'notice_notice', 1, 1, {SECOND}, 'Mini')"
    )
    .insert()
    .await
    .expect("block of the second store");
    save("1", "Notice_text", "Closed on <i>Monday</i>", false).await;
    save("1", "Notice_body_html", "<script>x</script>", false).await;
    save("1", "Notice_times", "9", false).await;
    save("1", "Notice_big", "1", false).await;
    save("1", "Notice_tone", "loud", false).await;
    save("0", "Notice_site", "whole site", false).await;

    let first = home(&app, "localhost").await;
    assert!(
        first.contains(
            "[Closed on &lt;i&gt;Monday&lt;/i&gt;][&lt;script&gt;x&lt;/script&gt;][10]big[loud][whole site]Notice@1.0"
        ),
        "{first}"
    );
    let second = home(&app, "second.example.com").await;
    assert!(
        second.contains("[Hello]") && second.contains("[whole site]"),
        "{second}"
    );
}

/// A secret setting never reaches a part: not its value, nor whether it has one.
#[laravel::test(app = create)]
async fn a_secret_setting_never_reaches_the_storefront(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    let probe = r#"<p class="probe">{% if plugin.config.token is defined %}known{% else %}unknown{% endif %}{% for name in plugin.config %}[{{ name }}]{% endfor %}</p>"#;
    notice_plugin("Notice", probe, &[]).await;
    save("1", "Notice_token", "tell-nobody", true).await;
    let html = home(&app, "localhost").await;
    assert!(html.contains(r#"<p class="probe">unknown"#), "{html}");
    assert!(html.contains("[text]") && !html.contains("[token]"), "{html}");
    assert!(!html.contains("tell-nobody"));
}

/// What was saved as a secret stays one: a version of the plugin that declares the same setting as plain text shows its
/// default, in the store that saved it and for a setting of the whole site.
#[laravel::test(app = create)]
async fn a_saved_secret_stays_secret_when_the_plugin_calls_it_text(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    notice_plugin("Notice", NOTICE, &[]).await;
    save("1", "Notice_text", "tell-nobody", true).await;
    save("0", "Notice_site", "tell-nobody-either", true).await;
    save("1", "Notice_tone", "loud", false).await;
    let html = home(&app, "localhost").await;
    assert!(!html.contains("tell-nobody"), "{html}");
    assert!(
        html.contains("[Hello]") && html.contains("[loud][everywhere]"),
        "{html}"
    );
}

/// A secret the administrator cleared is an empty text for the part, as it is in the form; the default does not come back.
#[laravel::test(app = create)]
async fn a_cleared_secret_is_an_empty_text(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    notice_plugin("Notice", NOTICE, &[]).await;
    save("1", "Notice_text", "", false).await;
    db::query!("UPDATE gp247_admin_config SET security = 1 WHERE key = 'Notice_text'")
        .update()
        .await
        .expect("what clearing a secret leaves");
    let html = home(&app, "localhost").await;
    assert!(html.contains(r#"<p class="notice">[][&lt;b&gt;none"#), "{html}");
}

/// Two plugins on one page each see their own settings.
#[laravel::test(app = create)]
async fn a_part_sees_the_settings_of_its_own_plugin_only(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    let block = r#"<i>{{ plugin.key }}={{ plugin.config.text }}</i>"#;
    notice_plugin("Notice", block, &[]).await;
    notice_plugin("Other", block, &[]).await;
    save("1", "Notice_text", "mine", false).await;
    let html = home(&app, "localhost").await;
    assert!(
        html.contains("<i>Notice=mine</i>") && html.contains("<i>Other=Hello</i>"),
        "{html}"
    );
}

/// A part shows the files of its plugin, else those of the platform, never those of the template in use.
#[laravel::test(app = create)]
async fn a_part_uses_the_files_of_its_plugin(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    let block =
        "<p>[{{ asset('img/badge.svg') }}][{{ asset('css/mini.css') }}][{{ asset('gp247-components.css') }}]</p>";
    notice_plugin("Notice", block, &[("img/badge.svg", "<svg/>")]).await;
    let html = home(&app, "localhost").await;
    assert!(html.contains("/plugin-assets/Notice/1.0/img/badge.svg?id="), "{html}");
    assert!(html.contains("][]["), "a file of the template is not found: {html}");
    assert!(!html.contains("[]</p>"), "a file of the platform is found: {html}");
}

/// The files of a running plugin are served for good from the address its parts give, SVG without the right to run anything; a path outside `public/`,
/// another version, or a file of an unknown type is not found.
#[laravel::test(app = create)]
async fn the_files_of_a_running_plugin_are_served(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    let files = [("img/badge.svg", "<svg/>"), ("css/a.css", "p{}")];
    notice_plugin("Notice", "<i>{{ asset('css/a.css') }}</i>", &files).await;
    let html = home(&app, "localhost").await;
    let start = html
        .find("/plugin-assets/Notice/1.0/css/a.css?id=")
        .expect("an address marked with the contents");
    let address = html[start..].split('<').next().expect("the address");
    app.get(address)
        .await
        .assert_ok()
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("cache-control", "public, max-age=31536000, immutable");
    app.get("/plugin-assets/Notice/1.0/css/a.css")
        .await
        .assert_ok()
        .assert_header("cache-control", "no-cache");
    let svg = app.get("/plugin-assets/Notice/1.0/img/badge.svg").await;
    svg.assert_header_missing("set-cookie");
    svg.assert_ok();
    let policy = svg.header("content-security-policy").unwrap_or_default();
    assert!(policy.starts_with("sandbox"), "{policy}");
    for path in [
        "Notice/1.1/css/a.css",
        "Notice/1.0/css/b.css",
        "Notice/1.0/..%2Fgp247.json",
        "Notice/1.0/../gp247.json",
        "Notice/1.0/css/..%2F..%2F..%2Fgp247.json",
        "Nobody/1.0/css/a.css",
        "Mini/1.0/css/mini.css",
    ] {
        app.get(format!("/plugin-assets/{path}")).await.assert_not_found();
    }
}

/// The files stop with the plugin: in the store that turned it off, then everywhere.
#[laravel::test(app = create)]
async fn the_files_of_a_plugin_stop_with_it(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    insert_store(SECOND, "second", "second.example.com", "Mini").await;
    notice_plugin("Notice", "x", &[("css/a.css", "p{}")]).await;
    let file = |host: &str| app.get(format!("http://{host}/plugin-assets/Notice/1.0/css/a.css"));
    file("second.example.com").await.assert_ok();
    let second = StoreId::parse(SECOND).expect("store");
    let service = lifecycle().await;
    service
        .set_enabled(PLUGINS, "Notice", Some(&second), false, &Actor::cli())
        .await
        .expect("off in the second store");
    file("second.example.com").await.assert_not_found();
    file("localhost").await.assert_ok();
    service
        .set_enabled(PLUGINS, "Notice", None, false, &Actor::cli())
        .await
        .expect("off everywhere");
    file("localhost").await.assert_not_found();
}
