//! Admin test application of the front CMS: core and front providers, the admin guard, Inertia pages rendered
//! into a bare root view, administrators with roles, and an empty template storage of its own, on the guarded
//! test database.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-006

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gp247_core::CoreServiceProvider;
use gp247_core::admin_shell::AdminUser;
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use gp247_front::FrontServiceProvider;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::inertia::{self, RootPage};
use laravel::testing::prelude::*;
use laravel::view::Html;

/// Admin prefix of the test application.
pub const ADMIN: &str = "/gp247_admin";
/// A second store of the test database (`STO-<ULID>`).
pub const OTHER_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W";

static STORAGE_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Builds the admin test application.
pub fn configure() -> ApplicationBuilder {
    // WHY: same reason as `super::configure`: each run gets a template storage no earlier run created.
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let storage = std::env::temp_dir().join("gp247-front-admin-templates").join(format!(
        "{}-{}-{}",
        std::process::id(),
        started,
        STORAGE_COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(FrontServiceProvider);
            providers.add(super::TestPluginProvider);
        })
        .with_env("GP247_THEME_STORAGE", storage.to_string_lossy().into_owned())
        .with_env(
            "GP247_PLUGIN_STORAGE",
            storage.join(".plugins").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_EXTENSION_STAGING",
            storage.join(".staging").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_SEO_SITEMAP_STORAGE",
            storage.join(".sitemaps").to_string_lossy().into_owned(),
        )
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/__theme/{code}", super::render_sample);
            });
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
/// translations, roles and front labels seeded (rolled back with the test).
pub async fn admin(username: &str, role: Option<&str>) -> AdminUser {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    gp247_front::front_admin::infrastructure::seed::seed_front_admin()
        .await
        .expect("seed front admin labels");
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
    let id = db::query!(
        "INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ('Test', 'test.grant', {http_uri}) RETURNING id"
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

/// Inserts store `id` (the root store `1` or [`OTHER_STORE`]) when the test database has none.
pub async fn ensure_store(id: &str, code: &str) {
    db::query!("INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template) VALUES ({id}, {code}, {code}, 'en', 'USD', 1, '') ON CONFLICT (id) DO NOTHING")
        .insert()
        .await
        .expect("insert store");
}

/// Sets the active languages of the test database to `codes` (others switched off; rolled back with the test).
pub async fn use_languages(codes: &[&str]) {
    db::query!("UPDATE gp247_admin_language SET status = 0")
        .update()
        .await
        .expect("switch languages off");
    for (sort, &code) in codes.iter().enumerate() {
        let sort = i32::try_from(sort).expect("few languages");
        let name = code.to_uppercase();
        db::query!("INSERT INTO gp247_admin_language (name, code, status, sort, rtl, icon) VALUES ({name}, {code}, 1, {sort}, 0, '') ON CONFLICT (code) DO UPDATE SET status = 1, sort = EXCLUDED.sort")
            .insert()
            .await
            .expect("activate language");
    }
}

/// Asserts that `page` renders the front page `expected` (`front::<page>`) and that its file exists in this crate.
#[track_caller]
pub fn assert_front_page(page: &laravel::inertia::AssertablePage, expected: &str) {
    let actual = &page.page().component;
    assert_eq!(
        actual,
        expected,
        "Inertia page component; props: {:?}",
        page.page().props
    );
    let name = expected.strip_prefix("front::").expect("a front page name");
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources/js/pages")
        .join(format!("{name}.tsx"));
    assert!(
        file.is_file(),
        "the front page `{expected}` has no file at {}",
        file.display()
    );
}
