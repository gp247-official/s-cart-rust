//! Feature-Test: installing the whole S-Cart application on an empty database, as on a new server, ends with a shop
//! that opens and an administrator who can sign in.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CMP-fresh-install-upgrade-equivalence
// @aidlc-story US-CMP-cache-table-prune
// @aidlc-story US-installer-deploy-single-binary-install
// @aidlc-story US-DEP-install-default-logo
// @aidlc-adr ADR-installer-deploy-sample-content
// @aidlc-adr ADR-installer-deploy-install-state-and-idempotency

use std::sync::Arc;

use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::installer_deploy::{InstallContext, InstallStep, StepFuture, StepKind, install_steps};
use gp247_core::testing::assert_test_database;
use laravel::config::{Config, Env};
use laravel::db::{self, AssertSqlSafe};
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The app on the guarded test database with the cache shared through the database, as on a small server.
fn database_cache() -> Application {
    app::testing::configure().with_env("CACHE_STORE", "database").create()
}

/// A server with the notice on and the keys of a production settings file (made up for the test).
///
/// WHY the test's own cache: a test application has one connection outside its transaction, which the installation lock
/// holds and the locks of the `database` cache would wait for. A server has a pool; the installation guide's systemd
/// setup is the real check of that combination.
fn server_settings() -> ApplicationBuilder {
    app::testing::configure()
        .with_env("GP247_INSTALL_GATE", "true")
        .with_env("APP_KEY", "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
        .with_env(
            "GP247_SECRET_KEY",
            "base64:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=",
        )
}

/// Application of [`server_settings`].
fn server() -> Application {
    server_settings().create()
}

/// Runs a command and returns the JSON envelope it printed.
async fn run(app: &Application, arguments: &[&str]) -> Value {
    let result = app.command_args(arguments).await;
    serde_json::from_str(result.output().trim()).unwrap_or_else(|e| panic!("{e}: {}", result.output()))
}

/// Drops every table of the test's own copy of the database (rolled back with the test).
async fn empty_database() {
    assert_test_database().await;
    db::query!("DROP SCHEMA public CASCADE")
        .statement()
        .await
        .expect("drop schema");
    db::query!("CREATE SCHEMA public")
        .statement()
        .await
        .expect("create schema");
}

/// When installing fails, the cache versions the seeds moved in the database are undone with the rows.
#[laravel::test(app = database_cache)]
async fn a_failed_data_step_also_undoes_the_cache_kept_in_the_database() {
    assert_test_database().await;
    let before = db::table("cache").count().await.expect("count");
    let outcome: laravel::Result<()> = db::transaction(async |_tx| {
        seed_languages().await?;
        Err(laravel::Error::from(std::io::Error::other("the last step fails")))
    })
    .await;
    assert!(outcome.is_err());
    assert_eq!(db::table("gp247_languages").count().await.expect("count"), 0);
    assert_eq!(db::table("cache").count().await.expect("count"), before);
}

/// On a database without any table the application starts and reports itself alive.
#[laravel::test(app = database_cache)]
async fn the_application_starts_on_an_empty_database(app: Application) {
    empty_database().await;
    app.get("/up").await.assert_ok();
    app.command_args(["gp247:doctor", "--json"]).await.assert_successful();
}

/// From an empty database to a working shop: every crate's data is there, the storefront and the admin sign-in page
/// open, the new administrator signs in, the doctor finds nothing blocking, and an update has nothing left to do.
#[laravel::test(app = server)]
async fn a_new_server_ends_with_an_open_shop(app: Application) {
    empty_database().await;
    let installed = run(
        &app,
        &[
            "gp247:install",
            "--force",
            "--admin-email",
            "owner@example.test",
            "--json",
        ],
    )
    .await;
    assert_eq!(installed["ok"], true, "{installed}");
    let steps: Vec<&str> = installed["data"]["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .filter_map(|step| step["name"].as_str())
        .collect();
    assert_eq!(
        steps,
        [
            "core.root_store",
            "core.store_settings",
            "core.product_texts",
            "core.countries",
            "core.languages",
            "core.rbac",
            "core.security_headers",
            "core.api_settings",
            "front.cms_groups",
            "front.labels",
            "front.sample_content",
            "shop.currencies",
            "shop.order_statuses",
            "shop.admin",
            "shop.address",
            "shop.shipping",
            "shop.payment_request",
            "shop.storefront",
            "shop.sample_content",
            "mcp.defaults",
            "google_captcha.labels",
            "product_rating.labels",
        ]
    );
    assert!(
        installed["data"]["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .all(|step| step["added"] != 0),
        "every step adds something to a new site: {installed}"
    );

    let name = db::query!("SELECT name FROM gp247_admin_store_description WHERE store_id = '1' AND lang = 'en'")
        .scalar::<String>()
        .await
        .expect("store name");
    assert_eq!(name.as_deref(), Some("S-Cart"), "the application names the product");

    assert_sample_site(&app).await;
    app.get("/gp247_admin/auth/login").await.assert_ok();
    let password = installed["data"]["admin"]["password"].as_str().expect("password");
    let signed_in = app
        .post("/gp247_admin/auth/login")
        .form([("username", "admin"), ("password", password)])
        .await;
    signed_in.assert_redirect_to("/gp247_admin");
    app.get("/gp247_admin").with_cookies_from(&signed_in).await.assert_ok();

    let doctor = run(&app, &["gp247:doctor", "--json"]).await;
    assert_eq!(doctor["data"]["summary"]["fail"], 0, "{doctor}");
    let updated = run(&app, &["gp247:update", "--json"]).await;
    assert_eq!(
        updated["data"],
        json!({ "migrations": [], "steps": [], "extensions": [] }),
        "{updated}"
    );
}

/// What every table holds, except the notes of caches, sessions and jobs: name, rows and a digest of them.
async fn contents() -> Vec<(String, i64, String)> {
    let tables = db::query!(
        "SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
         AND table_name NOT IN ('cache', 'cache_locks', 'sessions', 'jobs', 'failed_jobs') ORDER BY table_name"
    )
    .select_as::<String>()
    .await
    .expect("tables");
    let mut found = Vec::new();
    for table in tables {
        // gp247-sql-safe: a table name the database has just listed.
        let sql = format!(
            r#"SELECT COUNT(*), COALESCE(md5(string_agg(t::text, '|' ORDER BY t::text)), '') FROM "{table}" t"#
        );
        let (rows, digest) = db::default_connection()
            .expect("connection")
            // gp247-sql-safe: see above.
            .query(AssertSqlSafe(sql))
            .select_as::<(i64, String)>()
            .await
            .expect("contents")
            .remove(0);
        found.push((table, rows, digest));
    }
    found
}

/// Installing gives what installing and then updating gives: an update of a new site changes no row of any table.
#[laravel::test(app = server)]
async fn updating_a_new_site_changes_nothing(app: Application) {
    empty_database().await;
    let install = [
        "gp247:install",
        "--force",
        "--admin-email",
        "owner@example.test",
        "--json",
    ];
    assert_eq!(run(&app, &install).await["ok"], true);
    let installed = contents().await;
    assert!(installed.len() > 60, "{} tables", installed.len());
    assert_eq!(run(&app, &["gp247:update", "--json"]).await["ok"], true);
    for (before, after) in installed.iter().zip(contents().await) {
        assert_eq!(*before, after);
    }
}

/// Copies that ran out do not stay in the database for ever: the command removes them, as the application does by itself
/// about once an hour, and leaves the others.
#[laravel::test(app = database_cache)]
async fn copies_that_ran_out_are_removed_from_the_cache_table(app: Application) {
    assert_test_database().await;
    laravel::cache::put("gp247-test-old", 1, std::time::Duration::from_secs(60))
        .await
        .expect("put");
    laravel::cache::put("gp247-test-new", 1, std::time::Duration::from_secs(600))
        .await
        .expect("put");
    app.travel(laravel::time::ToSpan::minutes(5));
    app.command("cache:prune").await.assert_successful();
    let left = db::query!("SELECT COUNT(*) FROM cache WHERE key LIKE '%gp247-test-%'")
        .scalar::<i64>()
        .await
        .expect("count");
    assert_eq!(left, Some(1));
}

/// The home page of a new site: logo, icon, two banners, the welcome text and the menu, each once, and what they point to
/// is there.
async fn assert_sample_site(app: &Application) {
    let home = app.get("/").await;
    home.assert_ok();
    let html = home.text();
    for once in [
        r#"src="/s-cart/logo.png""#,
        r#"<link rel="icon" href="/s-cart/favicon.png">"#,
        "/vendor/front/images/banner/front-hero-1.jpg",
        "/vendor/front/images/banner/front-hero-2.jpg",
        "Welcome to S-Cart",
    ] {
        assert_eq!(html.matches(once).count(), 1, "{once}: {html}");
    }
    // The menu of small screens and the footer repeat these links, so they are counted in the main menu.
    let menu = html
        .split_once(r#"<nav class="gpf-nav""#)
        .and_then(|(_, rest)| rest.split_once("</nav>"))
        .map(|(menu, _)| menu)
        .expect("main menu");
    for once in [r#"href="/product""#, r#"href="/about.html""#] {
        assert_eq!(menu.matches(once).count(), 1, "{once}: {menu}");
    }
    for path in [
        "/s-cart/logo.png",
        "/s-cart/favicon.png",
        "/vendor/front/images/banner/front-hero-1.jpg",
        "/vendor/front/images/banner/front-hero-2.jpg",
        "/product",
        "/about.html",
    ] {
        app.get(path).await.assert_ok();
    }
}

/// Logo and icon of the installed root store.
async fn store_images() -> (Option<String>, Option<String>) {
    db::query!("SELECT logo, icon FROM gp247_admin_store WHERE id = '1'")
        .select_as()
        .await
        .expect("store")
        .remove(0)
}

/// A server whose settings name another product.
fn other_product() -> Application {
    server_settings()
        .with_env("GP247_INSTALL_PRODUCT_NAME", "Flower Market")
        .create()
}

/// A server whose settings choose another icon.
fn own_icon() -> Application {
    server_settings()
        .with_env("GP247_INSTALL_ICON", "/favicon.ico")
        .create()
}

/// Install arguments; `extra` is added to them.
fn install_arguments<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut arguments = vec![
        "gp247:install",
        "--force",
        "--admin-email",
        "owner@example.test",
        "--json",
    ];
    arguments.extend(extra);
    arguments
}

/// A site named after another product does not open with the S-Cart logo.
#[laravel::test(app = other_product)]
async fn a_site_of_another_product_has_no_s_cart_logo(app: Application) {
    assert_test_database().await;
    assert_eq!(run(&app, &install_arguments(&[])).await["ok"], true);
    assert_eq!(store_images().await, (None, None));
}

/// The images named in the settings win over those of S-Cart.
#[laravel::test(app = own_icon)]
async fn an_image_named_in_the_settings_replaces_the_s_cart_one(app: Application) {
    assert_test_database().await;
    assert_eq!(run(&app, &install_arguments(&[])).await["ok"], true);
    assert_eq!(
        store_images().await,
        (Some("/s-cart/logo.png".into()), Some("/favicon.ico".into()))
    );
}

/// A data step that fails after those of every crate.
struct BrokenStep;

impl InstallStep for BrokenStep {
    fn name(&self) -> &'static str {
        "test.broken"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async { Err(laravel::Error::from(std::io::Error::other("the last step fails"))) })
    }
}

/// Provider of [`BrokenStep`].
struct BrokenProvider;

impl ServiceProvider for BrokenProvider {
    fn config(&self, config: &mut Config, _: &Env) {
        install_steps(config).add(Arc::new(BrokenStep));
    }
}

/// A server with [`BrokenStep`].
fn broken_server() -> Application {
    server_settings()
        .with_providers(|providers| {
            providers.add(BrokenProvider);
        })
        .create()
}

/// An installation that fails leaves no sample content behind, so trying again starts clean.
#[laravel::test(app = broken_server)]
async fn a_failed_installation_leaves_no_sample_content(app: Application) {
    assert_test_database().await;
    let failed = run(&app, &install_arguments(&[])).await;
    assert_eq!(failed["error"]["code"], "step_failed", "{failed}");
    for table in [
        "gp247_admin_store",
        "gp247_front_page",
        "gp247_front_link",
        "gp247_front_layout_block",
    ] {
        assert_eq!(db::table(table).count().await.expect("count"), 0, "{table}");
    }
}

/// The owner who wants an empty site gets one, with the logo and without pages, links, banners or home page blocks.
#[laravel::test(app = server)]
async fn a_site_installed_without_sample_content_starts_empty(app: Application) {
    assert_test_database().await;
    let installed = run(&app, &install_arguments(&["--no-sample-content"])).await;
    assert_eq!(installed["ok"], true, "{installed}");
    for table in [
        "gp247_front_page",
        "gp247_front_link",
        "gp247_front_banner",
        "gp247_front_layout_block",
    ] {
        assert_eq!(db::table(table).count().await.expect("count"), 0, "{table}");
    }
    assert_eq!(store_images().await.0.as_deref(), Some("/s-cart/logo.png"));
    app.get("/").await.assert_ok().assert_dont_see("Welcome to S-Cart");
}

/// The settings file of this application carries its name, which the core does not know.
#[laravel::test(app = server)]
async fn the_settings_file_is_named_after_the_application(app: Application) {
    let file = std::env::temp_dir().join(format!("gp247-env-{}.env", laravel::str::random(12)));
    let path = file.to_string_lossy().to_string();
    let arguments = [
        "gp247:env-init",
        "--url",
        "https://shop.test",
        "--output",
        &path,
        "--json",
    ];
    assert_eq!(run(&app, &arguments).await["ok"], true);
    let contents = std::fs::read_to_string(&file).expect("settings file");
    std::fs::remove_file(&file).expect("clean up");
    for line in ["APP_NAME=S-Cart", "GP247_INSTALL_PRODUCT_NAME=S-Cart"] {
        assert!(contents.lines().any(|found| found == line), "{line}");
    }
}

/// A bundled plugin in use whose data is of an older version is listed by the update that brings it up to date, once.
#[laravel::test(app = server)]
async fn an_update_records_the_version_of_bundled_plugins_in_use(app: Application) {
    assert_test_database().await;
    run(
        &app,
        &[
            "gp247:install",
            "--force",
            "--admin-email",
            "owner@example.test",
            "--json",
        ],
    )
    .await;
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id, sort)
           VALUES ('', 'extension_version', 'AddressVN_installed_version', '0.9.0', '0', 0)"#
    )
    .insert()
    .await
    .expect("older data");
    let updated = run(&app, &["gp247:update", "--json"]).await;
    assert_eq!(
        updated["data"]["extensions"],
        json!([{ "key": "AddressVN", "from": "0.9.0", "to": "1.0.0" }]),
        "{updated}"
    );
    let again = run(&app, &["gp247:update", "--json"]).await;
    assert_eq!(again["data"]["extensions"], json!([]));
}

/// After going back to an older release, an update keeps the newer version recorded for a plugin's data.
#[laravel::test(app = server)]
async fn an_older_release_does_not_lower_the_version_of_a_plugins_data(app: Application) {
    empty_database().await;
    let install = [
        "gp247:install",
        "--force",
        "--admin-email",
        "owner@example.test",
        "--json",
    ];
    assert_eq!(run(&app, &install).await["ok"], true);
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id, sort)
           VALUES ('', 'extension_version', 'AddressVN_installed_version', '9.0.0', '0', 0)"#
    )
    .insert()
    .await
    .expect("newer data");
    let updated = run(&app, &["gp247:update", "--json"]).await;
    assert_eq!(updated["data"]["extensions"], json!([]), "{updated}");
}

/// A server whose Redis does not run.
fn without_redis() -> Application {
    app::testing::configure()
        .with_env("CACHE_STORE", "redis")
        .with_env("REDIS_URL", "redis://127.0.0.1:1")
        .create()
}

/// A stopped Redis is named by the check before installing and by the doctor, with what to do.
#[laravel::test(app = without_redis)]
async fn a_stopped_redis_is_named(app: Application) {
    let line = |envelope: &Value| {
        envelope["data"]["checks"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["name"] == "cache_connection"))
            .cloned()
            .unwrap_or_else(|| panic!("no line: {envelope}"))
    };
    let checked = run(&app, &["gp247:install", "--check", "--json"]).await;
    assert_eq!(line(&checked)["status"], "fail");
    let doctor = line(&run(&app, &["gp247:doctor", "--json"]).await);
    assert_eq!(doctor["status"], "warn");
    assert!(doctor["detail"].as_str().expect("detail").contains("redis"), "{doctor}");
}
