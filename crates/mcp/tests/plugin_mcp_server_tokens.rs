//! Feature-Test: an administrator makes tokens for their agents and ends them; the owner of the site watches over all of them and
//! sets what agents may do.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-access-token
// @aidlc-story US-plugin-mcp-server-connect-guide
// @aidlc-story US-plugin-mcp-server-package-install

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_mcp::plugin_mcp_server::infrastructure::install::{seed_labels, seed_permissions};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::{Agent, admin, create, give, setting, token_for};

const SCREEN: &str = "/gp247_admin/mcp/tokens";
const SETTINGS: &str = "/gp247_admin/mcp/settings";

/// The form of a token called `name`.
fn form(name: &str) -> Value {
    json!({ "name": name, "level": "read", "days": 30, "tools": [] })
}

/// Posts `form` to `path` as `user`.
async fn post(app: &Application, user: &AdminUser, path: &str, form: Value) -> TestResponse {
    app.post(path).from(SCREEN).acting_as(user).json(form).await
}

/// Ids of the tokens `user` sees on the screen.
async fn seen(app: &Application, user: &AdminUser) -> Vec<(String, String)> {
    let page = app.get(SCREEN).acting_as(user).await.assert_ok().assert_inertia();
    let tokens = page.page().props["tokens"].clone();
    tokens
        .as_array()
        .expect("tokens")
        .iter()
        .map(|token| {
            let text = |name: &str| token[name].as_str().expect("text").to_owned();
            (text("id"), text("name"))
        })
        .collect()
}

/// A token is made, shown on the next page, works, and is nowhere to be read afterwards.
#[laravel::test(app = create)]
async fn a_new_token_is_shown_once_and_works(app: Application) {
    setting("endpoint_enabled", "1").await;
    let owner = admin("owner", Some("administrator")).await;
    let page = app
        .post(SCREEN)
        .from(SCREEN)
        .acting_as(&owner)
        .json(json!({ "name": " Laptop ", "level": "read", "days": "10", "tools": ["store_info", "get_order"] }))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia();
    let token = page.page().flash["mcp_token"].as_str().expect("shown").to_owned();
    page.equals("tokens.0.name", "Laptop")
        .equals("tokens.0.write", false)
        .equals("tokens.0.expired", false)
        .equals("tokens.0.tools", json!(["get_order", "store_info"]))
        .equals("open", true)
        .equals("mayWrite", false)
        .equals("maxDays", 365);
    let agent = Agent { app: &app, token };
    assert_eq!(agent.tools().await, ["store_info", "get_order"]);
    let again = app.get(SCREEN).acting_as(&owner).await;
    assert!(!again.text().contains(&agent.token));
    let stored = db::query!(
        "SELECT (SELECT string_agg(token_hash, ' ') FROM gp247_api_access_token)
                || COALESCE((SELECT string_agg(input, ' ') FROM gp247_admin_log), '')"
    )
    .scalar::<String>()
    .await
    .expect("read")
    .expect("text");
    assert!(!stored.contains(&agent.token) && stored.contains("Laptop"));
}

/// What a token cannot be is told by field.
#[laravel::test(app = create)]
async fn a_bad_token_is_refused_by_field(app: Application) {
    let owner = admin("owner", Some("administrator")).await;
    setting("token_max_days", "90").await;
    for (field, value) in [
        ("name", json!("")),
        ("name", json!("x".repeat(101))),
        ("level", json!("write")),
        ("level", json!("all")),
        ("days", json!(0)),
        ("days", json!(91)),
        ("tools", json!(["drop_table"])),
    ] {
        let mut wrong = form("Laptop");
        wrong[field] = value;
        post(&app, &owner, SCREEN, wrong).await.assert_invalid(&[field]);
    }
    assert_eq!(seen(&app, &owner).await, []);
}

/// Everybody sees and ends their own tokens; an administrator of the site those of all.
#[laravel::test(app = create)]
async fn a_token_is_ended_by_its_owner_or_an_administrator(app: Application) {
    setting("endpoint_enabled", "1").await;
    let owner = admin("owner", Some("administrator")).await;
    let (bob, eve) = (admin("bob", None).await, admin("eve", None).await);
    for user in [&bob, &eve] {
        give(user, "mcp.use").await;
    }
    let (of_bob, of_eve) = (token_for(&bob, &[], 30).await, token_for(&eve, &[], 30).await);
    let bobs = seen(&app, &bob).await;
    assert_eq!((bobs.len(), seen(&app, &owner).await.len()), (1, 2));
    let revoke = |id: &str| format!("{SCREEN}/{id}/revoke");
    post(&app, &eve, &revoke(&bobs[0].0), json!({}))
        .await
        .assert_not_found();
    post(&app, &bob, &revoke(&bobs[0].0), json!({})).await.assert_redirect();
    let ask = async |token: &str| {
        let agent = Agent {
            app: &app,
            token: token.to_owned(),
        };
        agent.ask("server/discover", json!({})).await.status().as_u16()
    };
    assert_eq!((ask(&of_bob).await, ask(&of_eve).await), (401, 200));
    let eves = seen(&app, &eve).await;
    post(&app, &owner, &revoke(&eves[0].0), json!({}))
        .await
        .assert_redirect();
    assert_eq!(ask(&of_eve).await, 401);
    post(&app, &owner, &revoke(&eves[0].0), json!({}))
        .await
        .assert_not_found();
}

/// A token that ran out is shown as such; one ended by a new password is not shown.
#[laravel::test(app = create)]
async fn the_list_tells_which_tokens_count(app: Application) {
    let owner = admin("owner", Some("administrator")).await;
    let bob = admin("bob", None).await;
    token_for(&owner, &[], 1).await;
    token_for(&bob, &[], 30).await;
    db::query!("UPDATE gp247_admin_user SET password = 'another hash' WHERE username = 'bob'")
        .update()
        .await
        .expect("new password");
    app.travel(2.days());
    let page = app.get(SCREEN).acting_as(&owner).await.assert_ok().assert_inertia();
    page.equals("tokens.0.expired", true);
    assert_eq!(page.page().props["tokens"].as_array().map(Vec::len), Some(1));
}

/// The right to use MCP is not the right to set it up, and neither comes by itself.
#[laravel::test(app = create)]
async fn the_screens_ask_for_their_own_rights(app: Application) {
    let bob = admin("bob", None).await;
    let status = async |path: &str| app.get(path).acting_as(&bob).await.status().as_u16();
    assert_ne!(status(SCREEN).await, 200);
    give(&bob, "mcp.use").await;
    assert_eq!(status(SCREEN).await, 200);
    assert_ne!(status(SETTINGS).await, 200);
    let page = app.get(SCREEN).acting_as(&bob).await;
    page.assert_ok()
        .assert_inertia()
        .equals("mayConfigure", false)
        .equals("administrator", false);
    post(&app, &bob, SCREEN, form("Laptop")).await.assert_redirect();
    give(&bob, "mcp.configure").await;
    assert_eq!(status(SETTINGS).await, 200);
}

/// The owner opens MCP, turns a tool off and shows contact details on one screen; a number out of reason is refused.
#[laravel::test(app = create)]
async fn the_owner_sets_what_agents_may_do(app: Application) {
    let owner = admin("owner", Some("administrator")).await;
    let agent = Agent {
        app: &app,
        token: token_for(&owner, &[], 30).await,
    };
    let page = app.get(SETTINGS).acting_as(&owner).await;
    page.assert_ok()
        .assert_inertia()
        .equals("form.sections.0.fields.0.key", "mcp_endpoint_enabled")
        .equals("form.sections.0.fields.0.value", "0")
        .equals("form.sections.1.fields.0.value", "1");
    let values = json!({ "mcp_endpoint_enabled": "1", "mcp_tool_get_order": "0", "mcp_allowed_origins": "" });
    post(&app, &owner, SETTINGS, json!({ "values": values }))
        .await
        .assert_redirect();
    let tools = agent.tools().await;
    assert!(tools.contains(&"search_orders".to_owned()) && !tools.contains(&"get_order".to_owned()));
    let wrong = json!({ "values": { "mcp_throttle_per_minute": "0" } });
    post(&app, &owner, SETTINGS, wrong)
        .await
        .assert_invalid(&["values.mcp_throttle_per_minute"]);
}

/// Installing twice adds nothing twice, and every text of the screens is there in three languages.
#[laravel::test(app = create)]
async fn an_installation_adds_what_is_missing(_app: Application) {
    assert!(seed_labels().await.expect("labels") > 0);
    assert_eq!(seed_permissions().await.expect("permissions"), 2);
    assert_eq!(
        (
            seed_labels().await.expect("again"),
            seed_permissions().await.expect("again")
        ),
        (0, 0)
    );
    let odd = db::query!(
        "SELECT COUNT(*) FROM (SELECT code FROM gp247_languages WHERE code LIKE 'admin.mcp.%'
                               GROUP BY code HAVING COUNT(*) <> 3) o"
    )
    .scalar::<i64>()
    .await
    .expect("count");
    assert_eq!(odd, Some(0));
}
