//! Feature-Test: the Layout blocks screen offers only what the storefront renders (ADR-front-admin-layout-block-
//! pickers) — page types declared by the screens plus well-formed custom tokens, the positions the base layout
//! prints, block views of the store's template before plugin blocks, and pages of the store; a page block shows
//! that page's content on the storefront; a block belongs to the template its store uses and the list flags
//! blocks of another template.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-004
// @aidlc-story US-FADM-store-content-assignment
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-front-admin-layout-block-pickers
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

mod support;

use std::collections::BTreeSet;
use std::path::Path;

use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{install_and_activate, lifecycle, scratch_dir};
use gp247_front::front_admin::domain::layout::{FRONT_PAGES, POSITIONS};
use gp247_front::frontend_template_dev::ScreenId;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, assert_front_page, create, owner};
use support::{install, use_template};

/// A block as stored.
#[derive(Debug, db::FromRow)]
struct Stored {
    page: Option<String>,
    template: String,
    kind: String,
    text: Option<String>,
}

/// The block named `name`.
async fn stored(name: &str) -> Option<Stored> {
    db::query!(r#"SELECT page, template, "type" AS kind, text FROM gp247_front_layout_block WHERE name = {name}"#)
        .select_as::<Stored>()
        .await
        .unwrap()
        .into_iter()
        .next()
}

/// A block form posting `page`, `kind` and `text`.
fn block(name: &str, page: serde_json::Value, kind: &str, text: &str) -> serde_json::Value {
    json!({ "name": name, "position": "top", "page": page, "type": kind, "text": text, "sort": "1", "status": "1" })
}

/// The form of a raw HTML block, with the password the administrator types again.
fn raw(name: &str, page: serde_json::Value, html: &str) -> serde_json::Value {
    let mut form = block(name, page, "html", html);
    form["current_password"] = json!("Correct-Horse-9");
    form
}

/// The page picker offers every page, then each front page type, all emitted by a front screen.
#[laravel::test(app = create)]
async fn the_page_picker_offers_only_registered_page_types_and_all_pages(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let page = app
        .get(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&page, "front::layout_block/Index");
    let offered: Vec<String> = page.page().props["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|choice| choice["value"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(offered, ["*", "front_home", "front_page_detail", "front_search"]);
    let emitted: BTreeSet<&str> = ScreenId::ALL.iter().filter_map(|screen| screen.layout_page()).collect();
    for (token, _) in FRONT_PAGES {
        assert!(emitted.contains(token), "{token} is offered but no screen emits it");
    }
}

/// A custom token reaches the column when well-formed; `*` wins; a malformed token is refused.
#[laravel::test(app = create)]
async fn a_custom_page_token_is_accepted_only_when_well_formed(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(format!("{ADMIN}/layout_block/html"))
        .acting_as(&owner)
        .json(raw("B7 news", json!(["front_home", "news_detail"]), "<p>n</p>"))
        .await
        .assert_redirect();
    assert_eq!(
        stored("B7 news").await.unwrap().page.as_deref(),
        Some("front_home,news_detail")
    );
    app.post(format!("{ADMIN}/layout_block/html"))
        .acting_as(&owner)
        .json(raw("B7 all", json!(["front_home", "*"]), "<p>a</p>"))
        .await
        .assert_redirect();
    assert_eq!(stored("B7 all").await.unwrap().page.as_deref(), Some("*"));
    app.post(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .json(json!({ "name": "B7 bad", "position": "top_site", "page": ["News-Detail"], "type": "html", "text": "", "sort": "x" }))
        .await
        .assert_invalid(&["position", "page", "text", "sort"]);
}

/// Every position offered is printed by the base layout, and every position the base layout prints is offered.
#[laravel::test(app = create)]
async fn the_position_picker_matches_the_blocks_the_base_layout_prints(app: Application) {
    let _ = &app;
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/theme/base");
    let mut printed = BTreeSet::new();
    let mut stack = vec![base];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "html") {
                let source = std::fs::read_to_string(&path).unwrap();
                for (at, _) in source.match_indices("blocks.") {
                    let name: String = source[at + "blocks.".len()..]
                        .chars()
                        .take_while(|c| c.is_ascii_lowercase() || *c == '_')
                        .collect();
                    if !name.is_empty() {
                        printed.insert(name);
                    }
                }
            }
        }
    }
    let offered: BTreeSet<String> = POSITIONS.iter().map(|(key, _)| (*key).to_string()).collect();
    assert_eq!(offered, printed);
}

/// The view picker lists the block files of the store's template first, then plugin blocks it does not override.
#[laravel::test(app = create)]
async fn a_view_block_offers_template_blocks_before_plugin_blocks(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    install("override").await.expect("install the Override template");
    use_template("Override").await;
    let page = app
        .get(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("template", "Override");
    let views: Vec<String> = serde_json::from_value(page.page().props["views"].clone()).unwrap();
    assert_eq!(views, ["promo_box", "banner_image", "broken_box", "welcome"]);
    app.post(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .json(block("B7 view", json!(["*"]), "view", "not_a_block"))
        .await
        .assert_invalid(&["text"]);
    app.post(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .json(block("B7 view", json!(["*"]), "view", "promo_box"))
        .await
        .assert_redirect();
    let saved = stored("B7 view").await.unwrap();
    assert_eq!((saved.kind.as_str(), saved.template.as_str()), ("view", "Override"));
    assert_eq!(saved.text.as_deref(), Some("promo_box"));
}

/// A block of kind `page` prints the content of that page of the store on the storefront.
#[laravel::test(app = create)]
async fn a_page_block_shows_the_page_content_on_the_storefront(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    install("override").await.expect("install the Override template");
    use_template("Override").await;
    db::query!("INSERT INTO gp247_front_page (id, alias, status, store_id) VALUES ('PG-B7-BLOCK', 'b7-promo', 1, '1')")
        .insert()
        .await
        .unwrap();
    db::query!("INSERT INTO gp247_front_page_description (page_id, lang, name, content) VALUES ('PG-B7-BLOCK', 'en', 'Promo', '<p class=\"b7-page-block\">From the page</p>')")
        .insert()
        .await
        .unwrap();
    app.post(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .json(block("B7 page block", json!(["*"]), "page", "b7-promo"))
        .await
        .assert_redirect();
    app.get("/__theme/F01").await.assert_ok().assert_see("b7-page-block");
}

/// A new block takes the template its store renders with; the list flags blocks of another template.
#[laravel::test(app = create)]
async fn blocks_of_another_template_are_flagged_in_the_list(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(format!("{ADMIN}/layout_block/html"))
        .acting_as(&owner)
        .json(raw("B7 base", json!(["*"]), "<p>b</p>"))
        .await
        .assert_redirect();
    assert_eq!(stored("B7 base").await.unwrap().template, "base");
    install("override").await.expect("install the Override template");
    use_template("Override").await;
    let page = app
        .get(format!("{ADMIN}/layout_block?q=B7%20base"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("currentTemplate", "Override")
        .equals("rows.data.0.template", "base");
}

/// The search box keeps the blocks whose name contains the keyword; a keyword nothing contains leaves the list empty.
#[laravel::test(app = create)]
async fn the_block_list_finds_blocks_by_name(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    for name in ["Zq Banner", "Zq Footer"] {
        app.post(format!("{ADMIN}/layout_block/html"))
            .acting_as(&owner)
            .json(raw(name, json!(["*"]), "<p>b</p>"))
            .await
            .assert_redirect();
    }
    for (keyword, count) in [("footer", 1), ("Zq%20", 2), ("nothing-like-it", 0)] {
        app.get(format!("{ADMIN}/layout_block?q={keyword}"))
            .acting_as(&owner)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("rows.total", count);
    }
}

/// A script in a page is not printed by a block that shows the page, as the page itself does not print it.
#[laravel::test(app = create)]
async fn a_page_block_prints_the_page_without_its_scripts(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    install("override").await.expect("install the Override template");
    use_template("Override").await;
    db::query!(
        "INSERT INTO gp247_front_page (id, alias, status, store_id) VALUES ('PG-B16-BLOCK', 'b16-promo', 1, '1')"
    )
    .insert()
    .await
    .unwrap();
    db::query!("INSERT INTO gp247_front_page_description (page_id, lang, name, content) VALUES ('PG-B16-BLOCK', 'en', 'Promo', '<p class=\"b16-kept\">Kept</p><script>b16Stolen()</script><img src=\"/a.png\" onerror=\"b16Stolen()\">')")
        .insert()
        .await
        .unwrap();
    app.post(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .json(block("B16 page block", json!(["*"]), "page", "b16-promo"))
        .await
        .assert_redirect();
    let shown = app.get("/__theme/F01").await;
    shown.assert_ok().assert_see("b16-kept");
    assert!(!shown.text().contains("b16Stolen"), "the script reached the storefront");
}

/// A block of raw HTML runs in every visitor's browser, administrators' included, so only administrators write one; other
/// staff keep the other kinds, and may still move or rename a raw block as it stands.
#[laravel::test(app = create)]
async fn only_administrators_write_raw_html_blocks(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let staff = support::admin::admin("editor", None).await;
    support::admin::grant(&staff, "ANY::gp247_admin/layout_block,ANY::gp247_admin/layout_block/*").await;
    let blocks = format!("{ADMIN}/layout_block");

    app.post(&blocks)
        .acting_as(&staff)
        .json(block("B16 raw", json!(["*"]), "html", "<script>1</script>"))
        .await
        .assert_invalid(&["type"]);
    assert!(stored("B16 raw").await.is_none());
    app.get(&blocks)
        .acting_as(&staff)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("kinds", json!(["view", "page"]));

    app.post(format!("{blocks}/html"))
        .acting_as(&staff)
        .json(raw("B16 raw", json!(["*"]), "<script>1</script>"))
        .await
        .assert_invalid(&["type"]);
    assert!(
        stored("B16 raw").await.is_none(),
        "their own password makes nobody an administrator"
    );
    let mut guess = raw("B16 raw", json!(["*"]), "<script>1</script>");
    guess["current_password"] = json!("Not-the-password-1");
    app.post(format!("{blocks}/html"))
        .acting_as(&staff)
        .json(guess)
        .await
        .assert_invalid(&["type"])
        .assert_valid(&["current_password"]);
    app.post(format!("{blocks}/html"))
        .acting_as(&owner)
        .json(raw("B16 raw", json!(["*"]), "<p>one</p>"))
        .await
        .assert_redirect();
    let id: String = db::query!("SELECT id FROM gp247_front_layout_block WHERE name = 'B16 raw'")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    let one = format!("{blocks}/{id}");
    app.post(&one)
        .acting_as(&staff)
        .json(block("B16 raw", json!(["*"]), "html", "<p>two</p>"))
        .await
        .assert_invalid(&["type"]);
    app.post(format!("{one}/html"))
        .acting_as(&staff)
        .json(raw("B16 raw", json!(["*"]), "<p>two</p>"))
        .await
        .assert_invalid(&["type"]);
    app.post(&one)
        .acting_as(&staff)
        .json(block("B16 moved", json!(["front_home"]), "html", "<p>one</p>"))
        .await
        .assert_redirect();
    let moved = stored("B16 moved").await.expect("renamed");
    assert_eq!(
        (moved.page.as_deref(), moved.text.as_deref()),
        (Some("front_home"), Some("<p>one</p>"))
    );
}

/// Raw HTML runs beside the admin area in every visitor's browser, so writing it takes the administrator's own password
/// again, whichever form or address it comes through. Moving or renaming a block that keeps its HTML does not ask.
#[laravel::test(app = create)]
async fn raw_html_is_written_only_with_the_administrators_own_password(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let blocks = format!("{ADMIN}/layout_block");
    let save = |url: String, name: &str, html: &str, password: Option<&str>| {
        let mut form = block(name, json!(["*"]), "html", html);
        form["current_password"] = json!(password);
        app.post(url).acting_as(&owner).json(form)
    };
    let id = async |name: &str| {
        db::query!("SELECT id FROM gp247_front_layout_block WHERE name = {name}")
            .scalar::<String>()
            .await
            .expect("read the block")
            .expect("saved")
    };
    let html = async |name: &str| stored(name).await.and_then(|block| block.text);

    save(blocks.clone(), "B16 ask", "<p>one</p>", Some("Correct-Horse-9"))
        .await
        .assert_invalid(&["current_password"]);
    for password in [None, Some(""), Some(" "), Some("\0"), Some("Not-the-password-1")] {
        save(format!("{blocks}/html"), "B16 ask", "<p>one</p>", password)
            .await
            .assert_invalid(&["current_password"]);
    }
    assert!(stored("B16 ask").await.is_none());
    save(
        format!("{blocks}/html"),
        "B16 ask",
        "<p>one</p>",
        Some("Correct-Horse-9"),
    )
    .await
    .assert_redirect();
    let one = format!("{blocks}/{}", id("B16 ask").await);

    // Six tries a minute, counted with the other forms that ask for the password.
    save(format!("{one}/html"), "B16 ask", "<p>two</p>", Some("Correct-Horse-9"))
        .await
        .assert_status(429);
    app.post(format!("{ADMIN}/role"))
        .acting_as(&owner)
        .json(json!({ "name": "Helpers", "slug": "helpers", "current_password": "Correct-Horse-9" }))
        .await
        .assert_status(429);
    for turn in 0..7 {
        save(one.clone(), &format!("B16 turn {turn}"), "<p>one</p>", None)
            .await
            .assert_redirect();
    }
    laravel::cache::flush().await.expect("a minute later");

    save(one.clone(), "B16 turn 6", "<p>two</p>", None)
        .await
        .assert_invalid(&["current_password"]);
    save(
        format!("{one}/html"),
        "B16 turn 6",
        "<p>two</p>",
        Some("Not-the-password-1"),
    )
    .await
    .assert_invalid(&["current_password"]);
    assert_eq!(html("B16 turn 6").await.as_deref(), Some("<p>one</p>"));
    save(
        format!("{one}/html"),
        "B16 turn 6",
        "<p>two</p>",
        Some("Correct-Horse-9"),
    )
    .await
    .assert_redirect();
    assert_eq!(html("B16 turn 6").await.as_deref(), Some("<p>two</p>"));

    // A block of another kind does not become raw HTML without it either.
    app.post(&blocks)
        .acting_as(&owner)
        .json(block("B16 view", json!(["*"]), "view", "banner_image"))
        .await
        .assert_redirect();
    let view = format!("{blocks}/{}", id("B16 view").await);
    save(view, "B16 view", "<script>1</script>", None)
        .await
        .assert_invalid(&["current_password"]);
    assert_eq!(html("B16 view").await.as_deref(), Some("banner_image"));
}

/// A declarative plugin with the block views `promo_card`, which prints a text of the plugin, `promo_box`, a name the
/// `Override` template has too, and `Promo-Old`, a name no block can have.
fn card_plugin() -> std::path::PathBuf {
    let dir = scratch_dir("gp247-front-cards").join("Promo");
    let files = [
        (
            "views/blocks/promo_card.html",
            r#"<div class="promo-card">{{ t('ext.Promo.card') }}</div>"#,
        ),
        ("views/blocks/promo_box.html", "<div>box of the plugin</div>"),
        ("views/blocks/Promo-Old.html", "<div>old</div>"),
        ("lang/en.json", r#"{"ext.Promo.card": "Ten percent off"}"#),
    ];
    for (path, content) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().expect("folder")).expect("create folder");
        std::fs::write(path, content).expect("write file");
    }
    let manifest = json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "declarative", "configGroup": "Plugins",
        "configKey": "Promo", "configCode": "Other", "name": "Promo", "version": "1.0",
        "storeScope": "store", "permissions": ["storefront.blocks", "lang"]
    });
    std::fs::write(dir.join("gp247.json"), manifest.to_string()).expect("manifest");
    dir
}

/// Names the view picker offers to `user`.
async fn offered_views(app: &Application, user: &gp247_core::admin_shell::AdminUser) -> Vec<String> {
    let page = app
        .get(format!("{ADMIN}/layout_block"))
        .acting_as(user)
        .await
        .assert_ok()
        .assert_inertia();
    serde_json::from_value(page.page().props["views"].clone()).unwrap()
}

/// The owner places a block an installed plugin brings: the picker offers it after the blocks of the template and of the
/// product, saving and changing it work, and visitors see it. Turned off for the store, the plugin's blocks leave the
/// picker and the pages.
#[laravel::test(app = create)]
async fn a_block_of_an_installed_plugin_is_offered_placed_and_shown(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    install("override").await.expect("install the Override template");
    use_template("Override").await;
    install_and_activate(&card_plugin()).await.expect("install the plugin");
    assert_eq!(
        offered_views(&app, &owner).await,
        ["promo_box", "banner_image", "broken_box", "welcome", "promo_card"],
        "a name the template has is offered once, a name no block can have never"
    );

    app.post(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .json(block("B16 card", json!(["*"]), "view", "promo_card"))
        .await
        .assert_redirect();
    let id: String = db::query!("SELECT id FROM gp247_front_layout_block WHERE name = 'B16 card'")
        .scalar()
        .await
        .unwrap()
        .expect("saved");
    app.post(format!("{ADMIN}/layout_block/{id}"))
        .acting_as(&owner)
        .json(block("B16 card moved", json!(["*"]), "view", "promo_card"))
        .await
        .assert_redirect();
    assert_eq!(
        stored("B16 card moved").await.expect("renamed").text.as_deref(),
        Some("promo_card")
    );
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"<div class="promo-card">Ten percent off</div>"#);

    lifecycle()
        .await
        .set_enabled(
            ExtensionGroup::Plugins,
            "Promo",
            Some(&StoreId::root()),
            false,
            &Actor::cli(),
        )
        .await
        .expect("off for the store");
    assert!(!offered_views(&app, &owner).await.contains(&"promo_card".to_string()));
    app.post(format!("{ADMIN}/layout_block"))
        .acting_as(&owner)
        .json(block("B16 late", json!(["*"]), "view", "promo_card"))
        .await
        .assert_invalid(&["text"]);
    let page = app.get("/__theme/F01").await;
    page.assert_ok();
    assert!(!page.text().contains("promo-card"), "the plugin is off for this store");
}
