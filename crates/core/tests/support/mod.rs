//! Minimal test application for gp247-core Feature-Tests (framework `packages.md` pattern).
//!
//! The database URL always goes through the test-database guard (ADR-compat-foundation-test-database-guard),
//! so `refresh_database()` can never work on a development or shared database.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres

#![allow(dead_code)]

use gp247_core::CoreServiceProvider;
use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::compat_foundation::infrastructure::translations::set_current_locale;
use gp247_core::kernel::Locale;
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::inertia::{self, RootPage};
use laravel::prelude::{Params, data, view};
use laravel::testing::prelude::*;
use laravel::view::Html;

pub mod install;
pub mod mail;

/// Path of a test-only route that answers with the store bound to the request.
pub const STORE_PROBE: &str = "/__gp247_test/store";
/// Path of a test-only route rendering `t(key, name=...)` in a locale: `/__gp247_test/t/{locale}/{key}/{name}`.
pub const LABEL_PROBE: &str = "/__gp247_test/t";

/// Builds the test application: core provider on the guarded test database, plus test-only probes.
pub fn configure() -> ApplicationBuilder {
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
        })
        .with_views(|views, _| {
            views.namespace("gp247_test", "tests/views");
        })
        .with_auth(|auth, config| {
            gp247_core::admin_shell::admin_auth(auth, config);
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(TestInertia));
            });
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get(STORE_PROBE, async || {
                    current_store().map(|id| id.to_string()).unwrap_or_default()
                });
                route.get("/__gp247_test/t/{locale}/{key}/{name}", render_label);
            });
        });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// The core on the database for tests that need real commits (see `gp247_core::testing::ConcurrentDatabase`).
pub fn create_concurrent() -> Application {
    let builder = Application::configure().with_providers(|providers| {
        providers.add(CoreServiceProvider);
    });
    gp247_core::testing::guarded_concurrent_application(builder, env!("CARGO_MANIFEST_DIR")).create()
}

/// Inertia middleware of the test application: renders pages into a root view without Vite assets.
pub struct TestInertia;

impl inertia::Middleware for TestInertia {
    /// Admin shared props, as the application's middleware adds them.
    async fn share(&self, request: &laravel::http::Request) -> laravel::Result<inertia::Props> {
        gp247_core::admin_shell::share_admin(request).await
    }

    /// Errors render the core's error page, as in the application.
    fn error_page(&self) -> Option<&str> {
        Some("core::Error")
    }

    /// Root view holding only the page, so tests need no built frontend.
    fn root_view(&self, page: &RootPage<'_>) -> laravel::Result<Html> {
        page.view("gp247_test::inertia").render()
    }
}

/// Renders the label probe template in the requested locale.
async fn render_label(
    Params((locale, key, name)): Params<(String, String, String)>,
) -> laravel::Result<laravel::view::View> {
    set_current_locale(&Locale::parse(&locale)?);
    Ok(view("gp247_test::label", data! { key, name }))
}

/// Inserts an open store answering on `domain` (rolled back with the test transaction).
pub async fn insert_store(id: &str, code: &str, domain: &str) {
    db::query!("INSERT INTO gp247_admin_store (id, code, domain, language, currency, status) VALUES ({id}, {code}, {domain}, 'en', 'USD', 1)")
        .insert()
        .await
        .expect("insert store");
}

/// Creates one isolated application per test.
pub fn create() -> Application {
    configure().create()
}

/// Seeds the default translations (rolled back with the test) so pages and messages show real texts.
pub async fn seed_translations() {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
}

/// Seeds the default roles and gives `admin` the role `slug` (RBAC decides what every admin request may open).
pub async fn grant_role(admin: &AdminUser, slug: &str) {
    seed_rbac("gp247_admin").await.expect("seed default roles");
    assign_role(&admin.username, slug)
        .await
        .expect("assign role")
        .expect("known administrator and role");
}

/// Creates an active administrator `username` holding no role (rolled back with the test).
pub async fn staff(username: &str) -> AdminUser {
    seed_translations().await;
    laravel::model::create!(AdminUser {
        id: format!("AU-{username}"),
        username,
        password: "Correct-Horse-9",
        name: format!("Staff {username}"),
        email: format!("{username}@example.test"),
    })
    .await
    .expect("create staff")
}

/// Gives `admin` a permission of its own with `http_uri`, then tells the RBAC store grants changed.
pub async fn grant_permission(admin: &AdminUser, slug: &str, http_uri: &str) {
    let id = db::query!(
        "INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ({slug}, {slug}, {http_uri}) RETURNING id"
    )
    .scalar::<i32>()
    .await
    .expect("insert permission")
    .expect("permission id");
    let user = admin.id.as_str();
    db::query!("INSERT INTO gp247_admin_user_permission (user_id, permission_id) VALUES ({user}, {id})")
        .update()
        .await
        .expect("grant permission");
    rbac_changed().await;
}

/// Removes every permission given to `admin` directly, then tells the RBAC store grants changed.
pub async fn revoke_permissions(admin: &AdminUser) {
    let user = admin.id.as_str();
    db::query!("DELETE FROM gp247_admin_user_permission WHERE user_id = {user}")
        .update()
        .await
        .expect("revoke permissions");
    rbac_changed().await;
}

/// Bumps the RBAC version, as the role and permission screens do after a write.
pub async fn rbac_changed() {
    laravel::resolve::<gp247_core::rbac::application::snapshot::RbacStore>()
        .await
        .expect("RBAC store")
        .invalidate()
        .await
        .expect("bump RBAC version");
}

pub mod alerts;
pub mod extension_packages;
pub mod external_services;
pub mod media;
pub mod online_market;
pub mod operations;
pub mod security_headers;
