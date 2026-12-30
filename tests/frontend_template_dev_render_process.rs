//! Feature-Test (app level): templates and plugins a site owner installs render in sandbox processes — here the real
//! `s-cart` binary. A package that behaves during its check and turns bad on the live shop loses only its own
//! request: the admin area and the other pages go on, and the process is replaced.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::plugin_manager::application::sandbox::pool::{SandboxError, SandboxJob, SandboxPool};
use gp247_core::plugin_manager::infrastructure::sandbox::child::Launch;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{install_and_activate, scratch_dir};
use gp247_front::frontend_template_dev::application::render::ThemeEngine;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;

/// The application's own binary, which serves as sandbox process.
const PROGRAM: &str = env!("CARGO_BIN_EXE_s-cart");
/// Login page of the admin area.
const ADMIN: &str = "/gp247_admin/auth/login";
/// Text of the static error page.
const STATIC_ERROR: &str = "Sorry, this page cannot be shown right now.";
/// Only in the layout of GP247Front and its copies.
const BRAND: &str = r#"data-testid="gp247front-brand""#;
/// Doubles a text until all memory is used.
const EATS_MEMORY: &str =
    "{% set ns = namespace(s=store.name * 100000) %}{% for i in range(40) %}{% set ns.s = ns.s ~ ns.s %}{% endfor %}";
/// Searches a list that has practically no end; the engine's own step limit does not see it.
const NEVER_ENDS: &str = "{{ store.name in (range(100000) * 1000000000) }}";

/// The application with storages of its own and one sandbox process at a time, started from `program`.
fn configure(program: &str) -> ApplicationBuilder {
    let storage = scratch_dir("gp247-app-render-process");
    let path = |name: &str| storage.join(name).to_string_lossy().into_owned();
    app::testing::configure()
        .with_env("GP247_THEME_STORAGE", path("templates"))
        .with_env("GP247_PLUGIN_STORAGE", path("plugins"))
        .with_env("GP247_EXTENSION_STAGING", path(".staging"))
        .with_env("GP247_SEO_SITEMAP_STORAGE", path("sitemaps"))
        .with_env("GP247_SANDBOX_PROGRAM", program)
        .with_env("GP247_THEME_WORKERS", "1")
        // WHY so long: a new process of a debug build compiles its first page slowly on a busy machine.
        .with_env("GP247_THEME_TIMEOUT_MS", "20000")
}

/// The application with real sandbox processes.
fn create_app() -> Application {
    configure(PROGRAM).create()
}

/// The application with a time limit short enough to wait for.
fn with_short_limit() -> Application {
    configure(PROGRAM).with_env("GP247_THEME_TIMEOUT_MS", "4000").create()
}

/// The application on a system where no sandbox process starts.
fn without_processes() -> Application {
    configure("/no/such/program").create()
}

/// Root store in English with USD, one product and the platform's labels.
async fn shop_ready() {
    assert_test_database().await;
    seed_languages().await.expect("translations");
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ('1', 'root', 'localhost', 'en', 'USD', 1, '')
         ON CONFLICT (id) DO UPDATE SET language = 'en', currency = 'USD', template = '';
         DELETE FROM gp247_shop_currency WHERE code = 'USD';
         INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('US Dollar', 'USD', '$', 1, 2, 1, ',', 1, 1, 0);
         INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, created_at)
         VALUES ('PRD-mug', 'MUG', 'mug', 0, 1, 1, '1', 1234.5, 10, 0, CURRENT_TIMESTAMP);
         INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
         VALUES ('PRD-mug', 'en', 'Mug <&>', '', 'A mug', '');"
    )
    .unprepared()
    .await
    .expect("shop data");
}

/// Makes the root store use template `key`.
async fn use_template(key: &str) {
    db::query!("UPDATE gp247_admin_store SET template = {key} WHERE id = '1'")
        .update()
        .await
        .expect("template of the store");
}

/// A copy of GP247Front named `key`, changed by `change`.
fn copy_of_gp247front(key: &str, change: impl FnOnce(&Path)) -> PathBuf {
    let dir = scratch_dir("gp247-app-copies").join(key);
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("templates/GP247Front");
    gp247_core::testing::extensions::copy_dir(&source, &dir);
    let manifest = fs::read_to_string(dir.join("gp247.json")).expect("manifest");
    fs::write(dir.join("gp247.json"), manifest.replace("GP247Front", key)).expect("manifest");
    change(&dir);
    dir
}

/// Adds `source` to screen `view` of the package in `dir`, active only on the live shop: the check of a package shows
/// it the sample store, which has another name.
fn turn_bad_on_the_live_shop(dir: &Path, view: &str, source: &str) {
    let path = dir.join("views").join(view);
    let screen = fs::read_to_string(&path).expect("screen");
    let bad = format!("{{% block main %}}{{% if store.name != 'Demo Store' %}}{source}{{% endif %}}");
    assert!(screen.contains("{% block main %}"));
    fs::write(&path, screen.replace("{% block main %}", &bad)).expect("screen");
}

/// Installs template `key` with a home page running `source` on the live shop, and uses it.
async fn install_bad_home(key: &str, source: &str) {
    let package = copy_of_gp247front(key, |dir| turn_bad_on_the_live_shop(dir, "screen/home.html", source));
    install_and_activate(&package)
        .await
        .expect("the package passes its check");
    use_template(key).await;
}

/// The home page is lost, everything else goes on: the admin area and another page of the same template.
async fn only_the_home_page_is_lost(app: &Application) {
    app.get("/")
        .await
        .assert_status(500)
        .assert_see(STATIC_ERROR)
        .assert_dont_see("sandbox");
    app.get(ADMIN).await.assert_ok();
    app.get("/product").await.assert_ok().assert_see(BRAND);
}

/// A template that doubles a text up to gigabytes is stopped at the memory limit of its process.
#[laravel::test(app = create_app)]
async fn a_template_that_eats_memory_loses_only_its_own_page(app: Application) {
    shop_ready().await;
    install_bad_home("Hungry", EATS_MEMORY).await;
    let peak = watch::Peak::start();
    only_the_home_page_is_lost(&app).await;
    if let Some(megabytes) = peak.megabytes() {
        assert!(
            (20..=200).contains(&megabytes),
            "a process limited to 128 MB (and its 64 MB stack) used {megabytes} MB"
        );
    }
}

/// A template that never ends is stopped after the time limit, and its process is gone, not merely replaced.
#[laravel::test(app = with_short_limit)]
async fn a_template_that_never_ends_loses_only_its_own_page(app: Application) {
    shop_ready().await;
    install_bad_home("Endless", NEVER_ENDS).await;
    let started = Instant::now();
    only_the_home_page_is_lost(&app).await;
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "the visitor waited {:?}",
        started.elapsed()
    );
    watch::at_most_one_process_is_left().await;
}

/// While the only process is busy with a page that never ends, the admin area answers.
#[laravel::test(app = with_short_limit)]
async fn the_admin_area_answers_while_a_bad_template_renders(app: Application) {
    shop_ready().await;
    install_bad_home("Endless", NEVER_ENDS).await;
    let home_answered = AtomicBool::new(false);
    let home = async {
        app.get("/").await.assert_status(500);
        home_answered.store(true, Ordering::SeqCst);
    };
    let admin = async {
        // WHY a wait: the process must be at work on the page before the admin area is asked.
        watch::a_process_runs().await;
        app.get(ADMIN).await.assert_ok();
        assert!(
            !home_answered.load(Ordering::SeqCst),
            "the admin area waited for the bad page"
        );
    };
    tokio::join!(home, admin);
}

/// The third time a page breaks the limits, it is set aside: visitors see the platform's own page at once.
#[laravel::test(app = create_app)]
async fn a_page_that_keeps_breaking_the_limits_is_replaced_by_the_platform_page(app: Application) {
    shop_ready().await;
    install_bad_home("Hungry", EATS_MEMORY).await;
    for _ in 0..3 {
        app.get("/").await.assert_status(500).assert_see(STATIC_ERROR);
    }
    app.get("/")
        .await
        .assert_ok()
        .assert_dont_see(STATIC_ERROR)
        .assert_dont_see_html(BRAND);
    app.get("/product").await.assert_ok().assert_see(BRAND);
}

/// Asks for the home page, leaves once a process works on it, and returns when that process was stopped.
///
/// WHY no fixed time: on a busy machine the server may still be preparing the page. Leaving then renders nothing that
/// could break a limit, and can take the connection with the uncommitted data of this test away.
async fn leave_while_the_home_page_renders(app: &Application) {
    let engine = laravel::resolve::<ThemeEngine>().await.expect("theme engine");
    let pool = engine.sandbox().expect("sandbox processes");
    tokio::select! {
        answer = async { app.get("/").await } => panic!("a page that never ends was answered: {}", answer.status()),
        () = until_pages_at_work(pool, 1) => {}
    }
    // WHY enough: the broken limit is counted before this single-threaded test runs again.
    until_pages_at_work(pool, 0).await;
}

/// Waits until `count` pages hold a process, at most a minute.
async fn until_pages_at_work(pool: &SandboxPool, count: usize) {
    let started = Instant::now();
    while pool.pages_at_work() != count {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "{} pages at work, expected {count}",
            pool.pages_at_work()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A visitor who leaves before the page is stopped changes nothing: the broken limit still counts against the page.
#[laravel::test(app = with_two_seconds)]
async fn a_page_is_also_set_aside_when_the_visitors_leave_early(app: Application) {
    shop_ready().await;
    install_bad_home("Endless", NEVER_ENDS).await;
    for _ in 0..3 {
        leave_while_the_home_page_renders(&app).await;
    }
    app.get("/")
        .await
        .assert_ok()
        .assert_dont_see(STATIC_ERROR)
        .assert_dont_see_html(BRAND);
}

/// The application with the time limit of a new site.
fn with_two_seconds() -> Application {
    configure(PROGRAM).with_env("GP247_THEME_TIMEOUT_MS", "2000").create()
}

/// Views that use up all memory while they compile are refused at installation, and nothing is installed.
#[laravel::test(app = create_app)]
async fn packages_that_break_the_limits_while_compiling_are_refused(app: Application) {
    shop_ready().await;
    let text = "('a' * 99000000)";
    let bomb = format!("{{% if false %}}{{{{ {} }}}}{{% endif %}}", [text; 40].join(" ~ "));

    let template = copy_of_gp247front("Folded", |dir| {
        fs::write(dir.join("views/components/extra.html"), &bomb).expect("view");
    });
    let refusal = install_and_activate(&template).await.expect_err("refused").to_string();
    assert!(refusal.contains("too much memory or time"), "{refusal}");

    let plugin = scratch_dir("gp247-app-plugins").join("Folded");
    fs::create_dir_all(plugin.join("views/hooks")).expect("folder");
    fs::write(plugin.join("views/hooks/shop_product_detail_bottom.html"), &bomb).expect("partial");
    let manifest = serde_json::json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "declarative", "configGroup": "Plugins",
        "configKey": "Folded", "configCode": "Other", "name": "Folded", "version": "1.0",
        "storeScope": "store", "permissions": ["storefront.blocks"]
    });
    fs::write(plugin.join("gp247.json"), manifest.to_string()).expect("manifest");
    let refusal = install_and_activate(&plugin).await.expect_err("refused").to_string();
    assert!(refusal.contains("too much memory or time"), "{refusal}");

    let installed = db::query!("SELECT COUNT(*) AS n FROM gp247_admin_extension")
        .scalar::<i64>()
        .await
        .expect("count");
    assert_eq!(installed, Some(0));
    app.get("/").await.assert_ok();
}

/// An installed copy of GP247Front shows the very page the one delivered with the product shows: labels, links, prices,
/// form tokens and escaping are the same inside and outside a sandbox process.
#[laravel::test(app = create_app)]
async fn a_page_from_a_sandbox_process_is_the_page_the_server_renders(app: Application) {
    shop_ready().await;
    let visit = app.get("/product").await;
    let mut from_server = Vec::new();
    for page in ["/", "/product", "/product/mug.html", "/no-such-page"] {
        from_server.push((page, app.get(page).with_cookies_from(&visit).await));
    }
    install_and_activate(&copy_of_gp247front("GP247Front", |_| {}))
        .await
        .expect("installed");
    for (page, expected) in from_server {
        let shown = app.get(page).with_cookies_from(&visit).await;
        assert_eq!(shown.status(), expected.status(), "{page}");
        assert_eq!(shown.text(), expected.text(), "{page}");
    }
    assert!(
        watch::processes().is_none_or(|count| count == 1),
        "one process did it all"
    );
}

/// Where no sandbox process starts, the shop goes on with the platform's own pages, `gp247:doctor` says so, and no
/// package can be installed.
#[laravel::test(app = without_processes)]
async fn without_sandbox_processes_the_shop_shows_the_platform_pages(app: Application) {
    shop_ready().await;
    app.get("/product").await.assert_ok().assert_see(BRAND);
    let refusal = install_and_activate(&copy_of_gp247front("Copy", |_| {}))
        .await
        .expect_err("refused")
        .to_string();
    assert!(refusal.contains("could not be checked"), "{refusal}");
    let doctor = app.command_args(["gp247:doctor", "--json"]).await;
    let envelope: serde_json::Value = serde_json::from_str(doctor.output().trim()).expect("JSON");
    let line = envelope["data"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|line| line["name"] == "template_sandbox"))
        .expect("doctor line")
        .clone();
    // WHY `warn`: only checks of the environment itself make the doctor fail.
    assert_eq!(line["status"], "warn", "{line}");
    assert_eq!(
        line["detail"], "installed templates and plugins are not shown and cannot be installed",
        "{line}"
    );
}

/// The application with sandbox processes started from [`borrowed_program`].
fn with_borrowed_program() -> Application {
    configure(&borrowed_program().to_string_lossy()).create()
}

/// A second name of the application's binary, which a test can take away.
fn borrowed_program() -> PathBuf {
    static PROGRAM_COPY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let copy = PROGRAM_COPY.get_or_init(|| {
        let copy = scratch_dir("gp247-app-program").join(Path::new(PROGRAM).file_name().expect("file name"));
        // WHY a link first: the binary is large; the copy is for a temporary folder on another disk.
        if fs::hard_link(PROGRAM, &copy).is_err() {
            fs::copy(PROGRAM, &copy).expect("copy of the binary");
        }
        copy
    });
    copy.clone()
}

/// When processes stop starting after a template was installed, its pages give way to the platform's own.
#[laravel::test(app = with_borrowed_program)]
async fn an_installed_template_gives_way_when_no_process_starts_any_more(app: Application) {
    shop_ready().await;
    install_and_activate(&copy_of_gp247front("Copy", |_| {}))
        .await
        .expect("installed");
    use_template("Copy").await;
    let program = borrowed_program();
    fs::rename(&program, program.with_extension("away")).expect("take the program away");
    app.get("/product")
        .await
        .assert_ok()
        .assert_dont_see(STATIC_ERROR)
        .assert_dont_see_html(BRAND);
}

/// Installs declarative plugin `key` with `partial` on the product page.
async fn install_plugin(key: &str, partial: &str) {
    let dir = scratch_dir("gp247-app-plugins").join(key);
    fs::create_dir_all(dir.join("views/hooks")).expect("folder");
    fs::write(dir.join("views/hooks/shop_product_detail_bottom.html"), partial).expect("partial");
    let manifest = serde_json::json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "declarative", "configGroup": "Plugins",
        "configKey": key, "configCode": "Other", "name": key, "version": "1.0",
        "storeScope": "global", "permissions": ["storefront.blocks"]
    });
    fs::write(dir.join("gp247.json"), manifest.to_string()).expect("manifest");
    install_and_activate(&dir).await.expect("installed");
}

/// The part of a plugin shows on the product page of the delivered template, with the product's name escaped.
#[laravel::test(app = create_app)]
async fn a_plugin_part_shows_on_the_delivered_template(app: Application) {
    shop_ready().await;
    install_plugin("Promo", r#"<p class="promo">Promo for {{ product.name }}</p>"#).await;
    app.get("/product/mug.html")
        .await
        .assert_ok()
        .assert_see(BRAND)
        .assert_see_html(r#"<p class="promo">Promo for Mug &lt;&amp;&gt;</p>"#);
}

/// A part that renders in a process of its own still reads the settings of its plugin, without the secret one, and shows
/// a picture the plugin brings.
// @aidlc-story US-plugin-manager-extension-tiers
#[laravel::test(app = create_app)]
async fn a_plugin_part_reads_its_settings_and_files_from_a_sandbox_process(app: Application) {
    shop_ready().await;
    let dir = scratch_dir("gp247-app-plugins").join("Notice");
    let write = |path: &str, content: &str| {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().expect("folder")).expect("create folder");
        fs::write(file, content).expect("write file");
    };
    write("public/badge.svg", "<svg/>");
    write(
        "views/hooks/shop_product_detail_bottom.html",
        r#"<p class="notice">{{ plugin.config.text }}{% if plugin.config.token is defined %}token{% endif %}<img src="{{ asset('badge.svg') }}" alt=""></p>"#,
    );
    let manifest = serde_json::json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "declarative", "configGroup": "Plugins",
        "configKey": "Notice", "configCode": "Other", "name": "Notice", "version": "1.0",
        "permissions": ["storefront.blocks", "admin.config"],
        "admin": { "config": { "sections": [{ "id": "main", "title": "ext.Notice.title", "fields": [
            { "key": "text", "label": "ext.Notice.text", "type": "text", "default": "Free <gift>" },
            { "key": "token", "label": "ext.Notice.token", "type": "secret" }
        ] }] } }
    });
    write("gp247.json", &manifest.to_string());
    install_and_activate(&dir).await.expect("installed");
    let picture = "/plugin-assets/Notice/1.0/badge.svg";
    let page = app.get("/product/mug.html").await;
    page.assert_ok()
        .assert_see_html(r#"<p class="notice">Free &lt;gift&gt;<img src=""#)
        .assert_see_html(&format!("{picture}?id="))
        .assert_see_html(r#"" alt=""></p>"#);
    app.get(picture).await.assert_ok();
}

/// A plugin part that keeps breaking the limits is left out; the page keeps the delivered template.
#[laravel::test(app = create_app)]
async fn a_bad_plugin_part_is_left_out_after_three_failures(app: Application) {
    shop_ready().await;
    install_plugin("Hungry", &format!("<p class=\"hungry\">{EATS_MEMORY}</p>")).await;
    for _ in 0..3 {
        app.get("/product/mug.html").await.assert_status(500);
    }
    app.get("/product/mug.html")
        .await
        .assert_ok()
        .assert_see(BRAND)
        .assert_dont_see_html("hungry");
}

/// With an installed template, only the bad plugin part goes; the template stays.
#[laravel::test(app = create_app)]
async fn an_installed_template_stays_when_a_plugin_part_is_left_out(app: Application) {
    shop_ready().await;
    install_and_activate(&copy_of_gp247front("Copy", |_| {}))
        .await
        .expect("installed");
    use_template("Copy").await;
    install_plugin("Hungry", &format!("<p class=\"hungry\">{EATS_MEMORY}</p>")).await;
    for _ in 0..3 {
        app.get("/product/mug.html").await.assert_status(500);
    }
    app.get("/product/mug.html")
        .await
        .assert_ok()
        .assert_see(BRAND)
        .assert_see("/theme-assets/Copy/")
        .assert_dont_see_html("hungry");
}

/// A pool of one real process with `memory` MB.
fn pool(memory: u64) -> SandboxPool {
    SandboxPool::new(Ok(Launch::program(PROGRAM, memory)), 1)
}

/// Compiles `source` in `pool` within `timeout`.
async fn compile(pool: &SandboxPool, source: &str, timeout: Duration) -> Result<Vec<u8>, SandboxError> {
    let payload = serde_json::json!({ "a.html": source }).to_string();
    let job = SandboxJob::page("someone", "compile-partials", payload.as_bytes(), timeout);
    pool.run(job, &mut |_, _| Err("no answers".to_string())).await
}

/// Compiling alone can take for ever; the process ends at the time limit and the next job gets a new one.
#[tokio::test]
async fn a_view_that_never_finishes_compiling_is_stopped_in_time() {
    let pool = pool(128);
    let endless = "{% if false %}{{ 5 in ([1] * 1000000000000) }}{% endif %}";
    let end = compile(&pool, endless, Duration::from_secs(1)).await;
    assert!(matches!(end, Err(SandboxError::LimitExceeded(_))), "{end:?}");
    let next = compile(&pool, "{{ 1 }}", Duration::from_secs(20)).await;
    assert_eq!(next.as_deref(), Ok(&b"{}"[..]));
    watch::at_most_one_process_is_left().await;
}

/// A visitor who leaves before the page is ready does not keep the process.
#[tokio::test]
async fn a_caller_that_goes_away_leaves_no_process_behind() {
    let pool = pool(128);
    let endless = "{{ 5 in ([1] * 1000000000000) }}";
    let gone = tokio::time::timeout(Duration::from_secs(1), compile(&pool, endless, Duration::from_secs(60)));
    assert!(gone.await.is_err());
    let next = compile(&pool, "{{ 1 }}", Duration::from_secs(20)).await;
    assert_eq!(next.as_deref(), Ok(&b"{}"[..]));
    watch::at_most_one_process_is_left().await;
}

/// Pages of different owners never share a process, and the idle one of another owner makes room; the process of a
/// check ends with it.
#[tokio::test]
async fn a_process_works_for_one_owner_and_never_more_run_than_allowed() {
    let pool = pool(128);
    for owner in ["Mini@1.0", "Other@1.0", "Mini@1.0"] {
        let job = SandboxJob::page(owner, "compile-partials", b"{}", Duration::from_secs(20));
        let end = pool.run(job, &mut |_, _| Err("no answers".to_string())).await;
        assert_eq!(end.as_deref(), Ok(&b"{}"[..]));
        watch::at_most_one_process_is_left().await;
    }
    for _ in 0..2 {
        let job = SandboxJob::check("compile-partials", b"{}", Duration::from_secs(20));
        pool.run(job, &mut |_, _| Err("no answers".to_string()))
            .await
            .expect("checked");
        watch::at_most_one_process_is_left().await;
    }
}

/// A job that asks without end is stopped: its questions are work for the server.
#[laravel::test(app = create_app)]
async fn a_template_that_asks_without_end_loses_its_page(app: Application) {
    shop_ready().await;
    let asks = "{% for i in range(9000) %}{{ route('product.detail', i) }}{% endfor %}";
    install_bad_home("Curious", asks).await;
    only_the_home_page_is_lost(&app).await;
}

/// A memory limit the process does not accept is a reason not to work, not a reason to work without one.
#[tokio::test]
async fn a_process_without_its_limits_does_not_work() {
    let end = compile(&pool(1), "{{ 1 }}", Duration::from_secs(20)).await;
    assert!(matches!(end, Err(SandboxError::Unavailable(_))), "{end:?}");
}

/// Sandbox processes of this test, seen from outside (Linux; other systems tell nothing).
mod watch {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    /// Waits until `done` holds for the number of processes, at most 20 seconds; returns whether it did.
    async fn until(done: impl Fn(usize) -> bool) -> bool {
        let started = Instant::now();
        while processes().is_some_and(|count| !done(count)) {
            if started.elapsed() > Duration::from_secs(20) {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        true
    }

    /// Fails unless every process but one is gone soon.
    pub async fn at_most_one_process_is_left() {
        assert!(until(|count| count <= 1).await, "still running: {:?}", processes());
    }

    /// Waits until a process runs (where that cannot be seen: long enough for one to start).
    pub async fn a_process_runs() {
        if processes().is_none() {
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
        assert!(until(|count| count >= 1).await, "no process started");
    }

    /// The `field` lines, in kB, of every sandbox process started by this test.
    fn sizes(field: &str) -> Option<Vec<u64>> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let parent = format!("PPid:\t{}\n", std::process::id());
        let entries = std::fs::read_dir("/proc").ok()?;
        let statuses = entries
            .flatten()
            .filter_map(|entry| std::fs::read_to_string(entry.path().join("status")).ok())
            .filter(|status| status.contains(&parent));
        let size = |status: String| {
            let line = status.lines().find_map(|line| line.strip_prefix(field))?.to_string();
            line.split_whitespace().next()?.parse().ok()
        };
        Some(statuses.filter_map(size).collect())
    }

    /// Number of sandbox processes that run now.
    pub fn processes() -> Option<usize> {
        sizes("VmRSS:").map(|sizes| sizes.len())
    }

    /// The most memory any sandbox process used since the start.
    pub struct Peak {
        highest: Arc<AtomicU64>,
        stop: Arc<AtomicBool>,
    }

    impl Peak {
        pub fn start() -> Self {
            let (highest, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
            let (seen, stopped) = (highest.clone(), stop.clone());
            std::thread::spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    for size in sizes("VmHWM:").unwrap_or_default() {
                        seen.fetch_max(size, Ordering::Relaxed);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            });
            Self { highest, stop }
        }

        pub fn megabytes(self) -> Option<u64> {
            self.stop.store(true, Ordering::Relaxed);
            cfg!(target_os = "linux").then(|| self.highest.load(Ordering::Relaxed) / 1024)
        }
    }
}
