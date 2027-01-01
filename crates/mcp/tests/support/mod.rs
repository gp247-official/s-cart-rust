//! Test application of the MCP server: the shop with administrators, on the guarded test database, and an agent that talks to it.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-endpoint

#![allow(dead_code)]

use gp247_core::CoreServiceProvider;
use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::application::api::sessions::ApiClient;
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use gp247_core::rbac::application::snapshot::RbacStore;
use gp247_front::FrontServiceProvider;
use gp247_mcp::McpServiceProvider;
use gp247_mcp::plugin_mcp_server::application::catalog::Level;
use gp247_mcp::plugin_mcp_server::application::tokens::{NewToken, issue};
use gp247_mcp::plugin_mcp_server::infrastructure::install::{seed_labels, seed_permissions};
use gp247_shop::ShopServiceProvider;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::inertia::{self, RootPage};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::view::Html;
use serde_json::{Value, json};

/// Where agents connect.
pub const MCP: &str = "/api/core/mcp";

/// Builds the application.
pub fn configure() -> ApplicationBuilder {
    let sitemaps = std::env::temp_dir()
        .join("gp247-mcp-sitemaps")
        .join(laravel::str::uuid7().to_string());
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(FrontServiceProvider);
            providers.add(ShopServiceProvider);
            providers.add(McpServiceProvider);
        })
        .with_env("GP247_SEO_SITEMAP_STORAGE", sitemaps.to_string_lossy().into_owned())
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

/// One isolated application per test.
pub fn create() -> Application {
    configure().create()
}

/// Inertia middleware of the test application.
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

/// An active administrator `username` holding `role`, if any.
pub async fn admin(username: &str, role: Option<&str>) -> AdminUser {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    seed_labels().await.expect("seed labels");
    seed_permissions().await.expect("seed permissions");
    seed_rbac("gp247_admin").await.expect("seed roles");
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
        assign_role(&user.username, role)
            .await
            .expect("assign role")
            .expect("known administrator and role");
    }
    user
}

/// Gives `user` the permission `slug`.
pub async fn give(user: &AdminUser, slug: &str) {
    let id = user.id.as_str();
    db::query!(
        "INSERT INTO gp247_admin_user_permission (user_id, permission_id)
         SELECT {id}, id FROM gp247_admin_permission WHERE slug = {slug}"
    )
    .update()
    .await
    .expect("give the permission");
    rights_changed().await;
}

/// Gives `user` a permission of their own for `http_uri`.
pub async fn grant(user: &AdminUser, http_uri: &str) {
    let slug = format!("test.{}", laravel::str::random(8));
    db::query!("INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ({slug}, {slug}, {http_uri})")
        .insert()
        .await
        .expect("insert permission");
    give(user, &slug).await;
}

/// Tells every process that rights changed.
pub async fn rights_changed() {
    let store = laravel::resolve::<RbacStore>().await.expect("RBAC store");
    store.invalidate().await.expect("bump");
}

/// Saves setting `mcp_<name>`.
pub async fn setting(name: &str, value: &str) {
    let key = format!("mcp_{name}");
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort, detail)
           VALUES ('global', 'mcp_config', {key}, {value}, 0, '0', 0, '')
           ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value"#
    )
    .insert()
    .await
    .expect("save the setting");
}

/// A token of `user` for `days` that reads, limited to `tools`.
pub async fn token_for(user: &AdminUser, tools: &[&str], days: i64) -> String {
    token_of(user, Level::Read, tools, days).await
}

/// A token of `user` for `days` of `level`, limited to `tools`.
pub async fn token_of(user: &AdminUser, level: Level, tools: &[&str], days: i64) -> String {
    let new = NewToken {
        name: "Laptop".to_owned(),
        level,
        tools: tools.iter().map(ToString::to_string).collect(),
        days,
    };
    issue(user, &new, ApiClient::default()).await.expect("issue").0
}

/// MCP switched on, and an agent of an administrator who may do everything.
pub async fn owner(app: &Application) -> Agent<'_> {
    setting("endpoint_enabled", "1").await;
    let owner = admin("owner", Some("administrator")).await;
    Agent {
        app,
        token: token_for(&owner, &[], 30).await,
    }
}

/// An agent connected with a token, of the newer age of the protocol.
pub struct Agent<'a> {
    /// The shop.
    pub app: &'a Application,
    /// Its token.
    pub token: String,
}

impl Agent<'_> {
    /// The answer to `method` with `params`.
    pub async fn ask(&self, method: &str, mut params: Value) -> TestResponse {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let mut request = self
            .app
            .post(MCP)
            .token(&self.token)
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", method);
        if let Some(name) = params["name"].as_str() {
            request = request.header("mcp-name", name);
        }
        request
            .json(json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }))
            .await
    }

    /// Names of the tools it is offered.
    pub async fn tools(&self) -> Vec<String> {
        let answer = self.ask("tools/list", json!({})).await;
        answer.assert_ok();
        let body = body(&answer);
        let tools = body["result"]["tools"].as_array().expect("tools");
        tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("a name").to_owned())
            .collect()
    }

    /// The result of using `tool`.
    pub async fn result(&self, tool: &str, arguments: Value) -> Value {
        let answer = self
            .ask("tools/call", json!({ "name": tool, "arguments": arguments }))
            .await;
        answer.assert_ok();
        body(&answer)["result"].clone()
    }

    /// What `tool` finds.
    pub async fn found(&self, tool: &str, arguments: Value) -> Value {
        let result = self.result(tool, arguments).await;
        assert_eq!(result["isError"], false, "{result}");
        let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().expect("text")).expect("json");
        assert_eq!(text, result["structuredContent"], "told twice, the same");
        text
    }

    /// Why `tool` refuses.
    pub async fn refused(&self, tool: &str, arguments: Value) -> String {
        let result = self.result(tool, arguments).await;
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().expect("text").to_owned()
    }
}

/// An answer as JSON.
pub fn body(answer: &TestResponse) -> Value {
    serde_json::from_str(&answer.text()).expect("a JSON answer")
}

/// The lines agents left in the operation log: `(user, path, input)`.
pub async fn log() -> Vec<(String, String, Value)> {
    db::query!("SELECT user_id, path, input FROM gp247_admin_log WHERE method = 'MCP' ORDER BY id")
        .select_as::<(String, String, String)>()
        .await
        .expect("read the log")
        .into_iter()
        .map(|(user, path, input)| (user, path, serde_json::from_str(&input).expect("json")))
        .collect()
}
