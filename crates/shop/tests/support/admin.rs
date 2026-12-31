//! Admin test application of the shop catalog: core, front and shop providers, the admin guard, Inertia pages rendered
//! into a bare root view, and administrators with roles, on the guarded test database.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-007

use gp247_core::CoreServiceProvider;
use gp247_core::admin_shell::AdminUser;
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use gp247_front::FrontServiceProvider;
use gp247_shop::ShopServiceProvider;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::inertia::{self, RootPage};
use laravel::testing::prelude::*;
use laravel::view::Html;

/// Admin prefix of the test application.
pub const ADMIN: &str = "/gp247_admin";

/// Builds the admin test application (the front crate is part of it: catalog writes keep SEO in its tables).
pub fn configure() -> ApplicationBuilder {
    build()
}

/// Builds the admin test application with template, plugin and staging storages of its own.
pub fn configure_with_front() -> ApplicationBuilder {
    let storage = std::env::temp_dir().join("gp247-shop-admin-front").join(format!(
        "{}-{}",
        std::process::id(),
        laravel::str::uuid7()
    ));
    build()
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
}

/// One isolated admin application with its own storages per test.
pub fn create_with_front() -> Application {
    configure_with_front().create()
}

/// The admin application.
fn build() -> ApplicationBuilder {
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(FrontServiceProvider);
            providers.add(ShopServiceProvider);
        })
        .with_env("GP247_SEO_SITEMAP_STORAGE", super::sitemap_storage())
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
        });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// One isolated admin application per test.
pub fn create() -> Application {
    configure().create()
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

/// Creates an active administrator `username` holding role `role` (`None` = no role), with the default
/// translations, roles and catalog labels seeded (rolled back with the test).
pub async fn admin(username: &str, role: Option<&str>) -> AdminUser {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    gp247_shop::shop_admin::infrastructure::seed::seed_shop_admin()
        .await
        .expect("seed shop admin");
    let user = laravel::model::create!(AdminUser {
        id: format!("AU-{username}"),
        username,
        password: "Correct-Horse-9",
        name: format!("Admin {username}"),
        email: format!("{username}@example.test"),
    })
    .await
    .expect("create administrator");
    if let Some(role) = role {
        seed_rbac("gp247_admin").await.expect("seed default roles");
        assign_role(&user.username, role)
            .await
            .expect("assign role")
            .expect("known administrator and role");
    }
    user
}

/// Gives `user` a permission of its own with `http_uri`.
pub async fn grant(user: &AdminUser, http_uri: &str) {
    let slug = format!("test.{}", user.username);
    let id = db::query!(
        "INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ({slug}, {slug}, {http_uri}) RETURNING id"
    )
    .scalar::<i32>()
    .await
    .expect("insert permission")
    .expect("permission id");
    let user = user.id.as_str();
    db::query!("INSERT INTO gp247_admin_user_permission (user_id, permission_id) VALUES ({user}, {id})")
        .update()
        .await
        .expect("grant permission");
    laravel::resolve::<gp247_core::rbac::application::snapshot::RbacStore>()
        .await
        .expect("RBAC store")
        .invalidate()
        .await
        .expect("bump RBAC version");
}

/// An administrator holding the `administrator` role.
pub async fn owner() -> AdminUser {
    admin("owner", Some("administrator")).await
}

/// Asserts that `page` renders the shop page `expected` (`shop::<page>`) and that its file exists in this crate.
///
/// The core helper resolves pages from the outermost workspace, which is another checkout when tests run in a git
/// worktree nested in the repository; this one looks in the crate under test.
#[track_caller]
pub fn assert_shop_page(page: &laravel::inertia::AssertablePage, expected: &str) {
    let actual = &page.page().component;
    assert_eq!(
        actual,
        expected,
        "Inertia page component; props: {:?}",
        page.page().props
    );
    let name = expected.strip_prefix("shop::").expect("a shop page name");
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources/js/pages")
        .join(format!("{name}.tsx"));
    assert!(
        file.is_file(),
        "the shop page `{expected}` has no file at {}",
        file.display()
    );
}
