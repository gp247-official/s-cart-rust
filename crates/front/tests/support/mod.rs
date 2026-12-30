//! Minimal test application for gp247-front Feature-Tests (framework `packages.md` pattern): the core and front
//! providers on the guarded test database, a stand-in plugin that registers a block, a hook and a route, and
//! test-only routes that render screens through `render_screen` with the data map's sample context.
//!
//! The database URL always goes through the test-database guard (ADR-compat-foundation-test-database-guard).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format

#![allow(dead_code)]

pub mod admin;
pub mod seo;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gp247_core::CoreServiceProvider;
use gp247_core::kernel::{Currency, CurrencyCode, ExchangeRate, Locale};
use gp247_core::plugin_manager::application::lifecycle::{LifecycleError, Staged};
use gp247_core::testing::extensions::{activate, copy_dir, install_and_activate, signed_copy};
use gp247_front::FrontServiceProvider;
use gp247_front::frontend_template_dev::testing::sample_context;
use gp247_front::frontend_template_dev::{RenderRequest, ScreenId, ThemeEngine, render_screen, theme_extensions};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::http::Response;
use laravel::prelude::{Params, Session};
use laravel::testing::prelude::*;

/// Path of the test route rendering a screen by code: `/__theme/{code}` or `/__theme/{code}/{variant}`.
pub const SCREEN_ROUTE: &str = "/__theme";
/// Owner name of the stand-in plugin.
pub const PLUGIN: &str = "test-plugin";

static STORAGE_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Stand-in for a plugin crate: registers a block view, a hook partial and a storefront route.
pub struct TestPluginProvider;

/// Redirect source the test plugin registers.
pub const REDIRECT_SOURCE: &str = "testplug";

/// Adds a slogan to the organization's structured data, and tries to replace its name (which must be ignored).
pub struct TestSlogan;

impl gp247_front::seo::application::registry::JsonLdExtender for TestSlogan {
    fn fields(
        &self,
        _context: &gp247_front::seo::application::registry::JsonLdContext,
    ) -> laravel::Result<serde_json::Map<String, serde_json::Value>> {
        let mut fields = serde_json::Map::new();
        fields.insert("slogan".into(), "Plugin slogan".into());
        fields.insert("name".into(), "Hijacked".into());
        Ok(fields)
    }
}

impl ServiceProvider for TestPluginProvider {
    /// Registers the plugin's theme extensions and its SEO declarations (a redirect source, a content type whose
    /// table was never created, and one more field in the organization's structured data).
    fn config(&self, config: &mut Config, _env: &Env) {
        gp247_front::seo::application::registry::seo_extensions(config)
            .redirect_source(REDIRECT_SOURCE, "Test importer")
            .content_type(gp247_front::seo::application::registry::ContentType {
                key: "ghost".to_string(),
                label: "Ghost".to_string(),
                route: None,
                url: None,
                source: Some(gp247_front::seo::application::registry::ContentSource {
                    table: "gp247_test_no_such_table",
                    description_table: None,
                    foreign_key: "id",
                    name_column: "name",
                    description_column: None,
                    edit_path: None,
                }),
            })
            .jsonld_extender(
                gp247_front::seo::application::registry::JsonLdScope::Organization,
                std::sync::Arc::new(TestSlogan),
            );
        theme_extensions(config)
            .block(
                "promo_box",
                PLUGIN,
                r#"<div class="plugin-promo">Plugin promo for {{ store.name }}</div>"#,
            )
            .block("broken_box", PLUGIN, "{{ no_such_value }}")
            .hook(
                "shop_product_detail_bottom",
                PLUGIN,
                r#"<p class="rating">Rating of {{ product.name }}</p>"#,
            )
            .hook(
                "shop_product_detail_bottom",
                "broken-plugin",
                "{{ product.name|no_such_filter }}",
            )
            .route("test.product", PLUGIN, |args| {
                Ok(format!("/product/{}", args.get("alias", 0).unwrap_or_default()))
            });
    }

    /// Nothing to register.
    fn register(&self, _app: &mut Registrar) {}
}

/// Builds the test application with an empty template storage of its own.
pub fn configure() -> ApplicationBuilder {
    // WHY: nextest runs each test in its own process, so the counter alone is always 0 and the process id is
    // reused by Windows across runs; the start time makes the directory one that no earlier run created.
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let storage = std::env::temp_dir().join("gp247-front-templates").join(format!(
        "{}-{}-{}",
        std::process::id(),
        started,
        STORAGE_COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(FrontServiceProvider);
            providers.add(TestPluginProvider);
        })
        .with_auth(|auth, config| {
            gp247_core::admin_shell::admin_auth(auth, config);
        })
        .with_env(
            "GP247_THEME_STORAGE",
            storage.join("templates").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_PLUGIN_STORAGE",
            storage.join("plugins").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_EXTENSION_STAGING",
            storage.join(".staging").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_SEO_SITEMAP_STORAGE",
            storage.join("sitemaps").to_string_lossy().into_owned(),
        )
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/__theme/{code}", render_sample);
                route.get("/__theme/{code}/{variant}", render_variant);
            });
        });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// Creates one isolated application per test.
pub fn create() -> Application {
    configure().create()
}

/// Test application in production mode (`APP_DEBUG=false`).
pub fn create_production() -> Application {
    configure().with_env("APP_DEBUG", "false").create()
}

/// Renders screen `code` with its sample context.
pub async fn render_sample(
    session: Session,
    Params(code): Params<String>,
    request: laravel::http::Request,
) -> laravel::Result<Response> {
    let query = gp247_front::seo::domain::url_scheme::parse_query(request.uri().query().unwrap_or_default());
    render_with(session, &code, "sample", query).await
}

/// Renders screen `code` with a variant of its sample context.
async fn render_variant(
    session: Session,
    Params((code, variant)): Params<(String, String)>,
) -> laravel::Result<Response> {
    render(session, &code, &variant).await
}

/// Variants: `xss` puts markup in visitor-visible text, `vi` renders in Vietnamese, `vnd` shows prices in dong,
/// `noproduct` drops the product (hooks get no value).
async fn render(session: Session, code: &str, variant: &str) -> laravel::Result<Response> {
    render_with(session, code, variant, Vec::new()).await
}

/// [`render`] with the query parameters of the page.
async fn render_with(
    session: Session,
    code: &str,
    variant: &str,
    query: Vec<(String, String)>,
) -> laravel::Result<Response> {
    let screen = ScreenId::from_code(code).ok_or_else(|| laravel::abort(404))?;
    let mut context = sample_context(screen);
    let mut request = RenderRequest::new()
        .with_csrf_token(session.token())
        .with_currency(currency("USD", "$", 2, true, ","))
        .with_query(query);
    match variant {
        "xss" => {
            context["store"]["name"] = "<script>alert('store')</script>".into();
            if context.get("page").is_some() {
                context["page"]["title"] = "<img src=x onerror=alert(1)>".into();
            }
        }
        "vi" => request = request.with_locale(Locale::parse("vi")?),
        "vnd" => request = request.with_currency(currency("VND", "₫", 0, false, ".")),
        "noproduct" => {
            if let Some(object) = context.as_object_mut() {
                object.remove("product");
            }
        }
        _ => {}
    }
    render_screen(screen, context, request).await
}

/// A display currency.
pub fn currency(code: &str, symbol: &str, precision: u8, symbol_first: bool, thousands: &str) -> Currency {
    Currency {
        code: CurrencyCode::parse(code).expect("test currency code"),
        name: code.to_string(),
        symbol: symbol.to_string(),
        precision,
        symbol_first,
        thousands: thousands.to_string(),
        exchange_rate: ExchangeRate::one(),
        is_base: true,
    }
}

/// Directory of fixture package `name`.
pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/templates")
        .join(name)
}

/// Installs fixture package `name` the way an administrator would: signed, through the plugin manager
/// (template validation included), its permissions approved, so it runs at once.
pub async fn install(name: &str) -> Result<Staged, LifecycleError> {
    install_and_activate(&fixture(name)).await
}

/// Installs a valid package as version `version` of `key`, then overwrites its files with fixture `name`
/// without validation, as a package edited by hand on the server after installation would be.
pub async fn place_unvalidated(name: &str, key: &str, version: &str) {
    let package = signed_copy(&fixture("mini")).await;
    let manifest = package.join("gp247.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest).expect("read manifest")).expect("parse manifest");
    value["configKey"] = key.into();
    value["configCode"] = key.into();
    value["name"] = key.into();
    value["version"] = version.into();
    std::fs::write(&manifest, value.to_string()).expect("write manifest");
    gp247_core::testing::extensions::resign(&package).await;
    activate(&package)
        .await
        .expect("activate the package edited afterwards");
    let engine = laravel::resolve::<ThemeEngine>().await.expect("theme engine");
    copy_dir(&fixture(name), &engine.storage().join(key).join(version));
    engine.expire();
}

/// The template storage of the running test application.
pub async fn storage() -> PathBuf {
    let engine = laravel::resolve::<ThemeEngine>().await.expect("theme engine");
    engine.storage().to_path_buf()
}

/// Sets the template of the root store, creating its row when the test database has none (the root store is
/// recognized by the site address even without one); rolled back with the test transaction.
pub async fn use_template(key: &str) {
    db::query!("INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template) VALUES ('1', 'root', 'localhost', 'en', 'USD', 1, {key}) ON CONFLICT (id) DO UPDATE SET template = EXCLUDED.template")
        .insert()
        .await
        .expect("set store template");
}

/// Inserts an open store answering on `domain` with template `template`.
pub async fn insert_store(id: &str, code: &str, domain: &str, template: &str) {
    db::query!("INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template) VALUES ({id}, {code}, {domain}, 'en', 'USD', 1, {template})")
        .insert()
        .await
        .expect("insert store");
}

/// Places an active layout block on the root store for `template`; `block` = `[id, name, position, page, type,
/// text]`.
pub async fn insert_block(template: &str, block: [&str; 6], sort: i32) {
    let [id, name, position, page, kind, text] = block;
    db::query!("INSERT INTO gp247_front_layout_block (id, name, position, page, type, text, status, sort, store_id, template) VALUES ({id}, {name}, {position}, {page}, {kind}, {text}, 1, {sort}, '1', {template})")
        .insert()
        .await
        .expect("insert layout block");
}

/// Seeds the default translations so pages show real texts.
pub async fn seed_translations() {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
}
