//! Test helpers for the bundled extensions (`extensions/*`): an administrator to open admin screens, configuration
//! rows written the way the admin saves them, and the broken variants of a real bundled manifest that the plugin
//! manager must refuse at start (ADR-plugin-manager-bundled-package-conformance).
//!
//! Enabled with the `testing` cargo feature; never compiled into release binaries.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-bundled-package-conformance

use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::inertia::{self, RootPage};
use laravel::view::Html;
use serde_json::Value;

use crate::admin_shell::AdminUser;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::compat_foundation::infrastructure::translations::seed_languages;
use crate::kernel::StoreId;
use crate::plugin_manager::application::records::Actor;
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::rbac::application::seed::{assign_role, seed_rbac};

/// Namespace of the root view the test applications render admin pages into.
const VIEWS: &str = "gp247_bundled_test";

/// `builder` ready for admin screens: the admin guard and an Inertia middleware rendering pages into a bare root view
/// (no built frontend needed), as the application's middleware does.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-bundled-plugin-toggle
pub fn admin_ready(builder: ApplicationBuilder) -> ApplicationBuilder {
    builder
        .with_views(|views, _| {
            views.namespace(VIEWS, concat!(env!("CARGO_MANIFEST_DIR"), "/tests/views"));
        })
        .with_auth(crate::admin_shell::admin_auth)
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(TestInertia));
            });
        })
}

/// Inertia middleware of the bundled extensions' test applications.
pub struct TestInertia;

impl inertia::Middleware for TestInertia {
    /// Admin shared props, as the application's middleware adds them.
    async fn share(&self, request: &laravel::http::Request) -> laravel::Result<inertia::Props> {
        crate::admin_shell::share_admin(request).await
    }

    /// Errors render the core's error page, as in the application.
    fn error_page(&self) -> Option<&str> {
        Some("core::Error")
    }

    /// Root view holding only the page.
    fn root_view(&self, page: &RootPage<'_>) -> laravel::Result<Html> {
        page.view(&format!("{VIEWS}::inertia")).render()
    }
}

/// Creates the administrator `username` holding the Administrator role, with the default translations (rolled back
/// with the test).
///
/// # Panics
///
/// When the test database refuses the rows.
pub async fn administrator(username: &str) -> AdminUser {
    seed_languages().await.expect("seed translations");
    let admin = laravel::model::create!(AdminUser {
        id: format!("AU-{username}"),
        username,
        password: "Correct-Horse-9",
        name: format!("Admin {username}"),
        email: format!("{username}@example.test"),
    })
    .await
    .expect("create administrator");
    seed_rbac("gp247_admin").await.expect("seed default roles");
    assign_role(&admin.username, "administrator")
        .await
        .expect("assign role")
        .expect("known administrator and role");
    admin
}

/// Writes setting `key` = `value` for `store` (encrypted when `secret`), then tells every process.
///
/// # Panics
///
/// When the test database or the configuration cache refuses.
pub async fn set_config(store: &StoreId, group: &str, key: &str, value: &str, secret: bool) {
    let repository = laravel::resolve::<CoreConfigRepository>()
        .await
        .expect("config repository");
    let (stored, security) = if secret {
        (repository.seal(value).expect("secret key configured"), 1)
    } else {
        (value.to_string(), 0)
    };
    let store_id = store.as_str();
    db::query!("DELETE FROM gp247_admin_config WHERE key = {key} AND store_id = {store_id}")
        .update()
        .await
        .expect("clear setting");
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, security, store_id, sort, detail)
         VALUES ({group}, {group}, {key}, {stored}, {security}, {store_id}, 0, '')"
    )
    .insert()
    .await
    .expect("write setting");
    repository.invalidate(store).await.expect("config cache");
}

/// Turns bundled plugin `key` on or off for every store, as an administrator does from the Extensions screen.
///
/// # Panics
///
/// When the plugin manager refuses.
pub async fn switch_plugin(key: &str, on: bool) {
    super::extensions::lifecycle()
        .await
        .set_enabled(ExtensionGroup::Plugins, key, None, on, &Actor::cli())
        .await
        .expect("switch plugin");
}

/// Broken variants of bundled manifest `json`, each with what was broken: every one must stop the start.
///
/// # Panics
///
/// When `json` is not a JSON object.
pub fn bundled_manifest_mutations(json: &str) -> Vec<(&'static str, String)> {
    let manifest: Value = serde_json::from_str(json).expect("a JSON manifest");
    let mut variants = Vec::new();
    let mut with = |what: &'static str, change: &dyn Fn(&mut Value)| {
        let mut broken = manifest.clone();
        change(&mut broken);
        variants.push((what, broken.to_string()));
    };
    with("tier is not bundled", &|m| m["tier"] = "declarative".into());
    with("group is not Plugins", &|m| m["configGroup"] = "Templates".into());
    with("capability without version", &|m| {
        if let Some(Value::Array(capabilities)) = m.get_mut("capabilities") {
            for capability in capabilities {
                if let Some(object) = capability.as_object_mut() {
                    object.remove("version");
                }
            }
        }
        if m.get("capabilities")
            .is_none_or(|c| c.as_array().is_none_or(Vec::is_empty))
        {
            m["capabilities"] = serde_json::json!([{ "name": "captcha" }]);
        }
    });
    with("platform without rust", &|m| {
        m["platforms"] = serde_json::json!(["php"])
    });
    with("invalid key", &|m| m["configKey"] = "not a key".into());
    with("invalid version", &|m| m["version"] = "one".into());
    variants.push(("not JSON", json.chars().take(json.chars().count() / 2).collect()));
    variants
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mutation_differs_from_the_manifest() {
        let manifest = r#"{"tier":"bundled","configGroup":"Plugins","configKey":"Demo","version":"1.0.0",
            "platforms":["rust"],"capabilities":[{"name":"captcha","version":1}]}"#;
        let variants = bundled_manifest_mutations(manifest);
        assert_eq!(variants.len(), 7);
        assert!(variants.iter().all(|(_, broken)| broken != manifest));
    }
}
