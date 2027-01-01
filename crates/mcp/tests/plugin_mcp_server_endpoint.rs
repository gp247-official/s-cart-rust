//! Feature-Test: agents connect only when the owner lets them, with a token that counts, and clients of both ages of the protocol
//! are served.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-endpoint
// @aidlc-story US-plugin-mcp-server-access-token
// @aidlc-adr ADR-plugin-mcp-server-protocol-implementation

mod support;

use gp247_core::compat_foundation::application::api::switches::{ALL, CORE, FRONT, turn};
use laravel::db;
use laravel::http::Method;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::{Agent, MCP, admin, body, configure, create, give, log, owner, setting, token_for};

const PROBE: &str = "/api/core/mcp-probe";

/// Asserts a refusal before the protocol: the shape of every refusal of the API.
#[track_caller]
fn assert_refused(answer: &TestResponse, status: u16, code: &str) {
    answer.assert_status(status);
    let body = body(answer);
    assert_eq!((&body["error"], &body["code"]), (&json!(1), &json!(code)), "{body}");
}

/// A request of the first age of the protocol.
async fn older(app: &Application, token: &str, message: Value) -> TestResponse {
    app.post(MCP).token(token).json(message).await
}

/// On a new site nothing tells that MCP is there; the owner's switch and the switch of the whole API both shut it.
#[laravel::test(app = create)]
async fn it_is_shut_until_the_owner_opens_it(app: Application) {
    let boss = admin("boss", Some("administrator")).await;
    let token = token_for(&boss, &[], 30).await;
    let agent = Agent { app: &app, token };
    assert_refused(&agent.ask("server/discover", json!({})).await, 404, "not_found");
    let nowhere = app.get("/api/core/nowhere").await;
    for path in [MCP, PROBE] {
        for answer in [
            app.get(path).await,
            app.post(path).await,
            app.put(path).await,
            app.patch(path).await,
            app.delete(path).await,
            app.request(Method::OPTIONS, path).await,
        ] {
            assert_refused(&answer, 404, "not_found");
            assert!(answer.header("allow").is_none(), "{path}");
            assert_eq!(
                answer.text(),
                nowhere.text(),
                "no different from an address that is not there"
            );
        }
    }
    setting("endpoint_enabled", "1").await;
    agent.ask("server/discover", json!({})).await.assert_ok();
    for group in [CORE, FRONT] {
        turn(group, false).await.expect("switch");
    }
    agent.ask("server/discover", json!({})).await.assert_ok();
    turn(ALL, false).await.expect("switch");
    assert_refused(&agent.ask("server/discover", json!({})).await, 404, "not_found");
}

/// A token that is missing, made up, run out or of a locked account: one answer for all.
#[laravel::test(app = create)]
async fn every_token_that_does_not_count_gets_one_answer(app: Application) {
    let agent = owner(&app).await;
    let (locked, short) = (
        admin("locked", Some("administrator")).await,
        admin("short", Some("administrator")).await,
    );
    let (of_locked, run_out) = (token_for(&locked, &[], 30).await, token_for(&short, &[], 1).await);
    db::query!("UPDATE gp247_admin_user SET status = 0 WHERE username = 'locked'")
        .update()
        .await
        .expect("lock");
    agent.ask("server/discover", json!({})).await.assert_ok();
    app.travel(25.hours());
    let mut bodies = Vec::new();
    for token in ["", "made-up", "gp247_at_made-up", of_locked.as_str(), run_out.as_str()] {
        let agent = Agent {
            app: &app,
            token: token.to_owned(),
        };
        let answer = agent.ask("tools/list", json!({})).await;
        assert_refused(&answer, 401, "unauthenticated");
        answer.assert_header("www-authenticate", "Bearer");
        bodies.push(answer.text());
    }
    bodies.dedup();
    assert_eq!(bodies.len(), 1);
    assert_eq!(log().await, [], "nobody is named in the log");
}

/// A new password ends the tokens of the account.
#[laravel::test(app = create)]
async fn a_new_password_ends_the_tokens(app: Application) {
    let agent = owner(&app).await;
    db::query!("UPDATE gp247_admin_user SET password = 'another hash' WHERE username = 'owner'")
        .update()
        .await
        .expect("new password");
    assert_refused(&agent.ask("server/discover", json!({})).await, 401, "unauthenticated");
}

/// The token of an agent does not open the REST API, and one of the REST API does not open MCP.
#[laravel::test(app = create)]
async fn a_token_opens_only_its_own_door(app: Application) {
    let agent = owner(&app).await;
    turn(CORE, true).await.expect("switch");
    assert_refused(
        &app.get("/api/v2/core/info").token(&agent.token).await,
        401,
        "unauthenticated",
    );
    let login = app
        .post("/api/v2/core/login")
        .json(json!({ "username": "owner", "password": "Correct-Horse-9" }))
        .await;
    login.assert_ok();
    let rest = body(&login)["data"]["access_token"]
        .as_str()
        .expect("a token")
        .to_owned();
    let other = Agent { app: &app, token: rest };
    assert_refused(&other.ask("server/discover", json!({})).await, 401, "unauthenticated");
}

/// An account needs the right to use MCP, and owes no new password.
#[laravel::test(app = create)]
async fn an_account_needs_the_right_to_use_it(app: Application) {
    setting("endpoint_enabled", "1").await;
    let bob = admin("bob", None).await;
    let agent = Agent {
        app: &app,
        token: token_for(&bob, &[], 30).await,
    };
    assert_refused(
        &agent.ask("server/discover", json!({})).await,
        403,
        "insufficient_scope",
    );
    give(&bob, "mcp.use").await;
    agent.ask("server/discover", json!({})).await.assert_ok();
    db::query!("UPDATE gp247_admin_user SET password_change_required = 1 WHERE username = 'bob'")
        .update()
        .await
        .expect("ask for a new password");
    assert_refused(
        &agent.ask("server/discover", json!({})).await,
        403,
        "password_change_required",
    );
}

/// A page of another site cannot call, unless the owner named it; a program without a page can.
#[laravel::test(app = create)]
async fn a_foreign_page_cannot_call(app: Application) {
    owner(&app).await;
    let from = async |origin: &str| app.get(PROBE).header("origin", origin).await;
    assert_refused(&from("https://evil.example").await, 403, "forbidden_origin");
    assert_refused(&from("null").await, 403, "forbidden_origin");
    let own = laravel::url::to("/");
    from(own.trim_end_matches('/')).await.assert_ok();
    setting("allowed_origins", "https://app.example.com, https://b.example").await;
    from("https://App.example.com").await.assert_ok();
    app.get(PROBE).await.assert_ok();
}

/// Too much at once, and too often, are refused.
#[laravel::test(app = create)]
async fn size_and_pace_are_limited(app: Application) {
    let agent = owner(&app).await;
    setting("max_request_kb", "1").await;
    let big = agent.ask("server/discover", json!({ "x": "y".repeat(1100) })).await;
    assert_refused(&big, 413, "payload_too_large");
    setting("throttle_per_minute", "3").await;
    app.freeze_time();
    app.travel(1.minutes());
    for _ in 0..3 {
        agent.ask("server/discover", json!({})).await.assert_ok();
    }
    let answer = agent.ask("server/discover", json!({})).await;
    assert_refused(&answer, 429, "too_many_attempts");
    assert!(answer.header("retry-after").is_some());
    let other = Agent {
        app: &app,
        token: "gp247_at_made-up".to_owned(),
    };
    for _ in 0..11 {
        assert_refused(&other.ask("server/discover", json!({})).await, 401, "unauthenticated");
    }
    assert_refused(&other.ask("server/discover", json!({})).await, 429, "too_many_attempts");
    app.travel(1.minutes());
    agent.ask("server/discover", json!({})).await.assert_ok();
}

/// A client of the newer age asks who is there, and every answer says who answered.
#[laravel::test(app = create)]
async fn a_client_of_the_newer_age_is_served(app: Application) {
    let agent = owner(&app).await;
    let answer = agent.ask("server/discover", json!({})).await;
    answer.assert_ok();
    let result = body(&answer)["result"].clone();
    assert_eq!(result["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(result["resultType"], "complete");
    assert_eq!(
        result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "GP247 Shop"
    );
    for gone in ["resources/list", "ping", "initialize"] {
        let unknown = agent.ask(gone, json!({})).await;
        unknown.assert_status(404);
        assert_eq!(body(&unknown)["error"]["code"], -32601, "{gone}");
    }
    let bare = app
        .post(MCP)
        .token(&agent.token)
        .header("mcp-protocol-version", "2026-07-28")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await;
    bare.assert_status(400);
    assert_eq!(body(&bare)["id"], 1);
}

/// A client of the first age opens, says it is ready, and uses tools, without a session.
#[laravel::test(app = create)]
async fn a_client_of_the_first_age_is_served(app: Application) {
    let agent = owner(&app).await;
    let token = agent.token.as_str();
    let hello = json!({
        "jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": { "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "old", "version": "1" } },
    });
    let answer = older(&app, token, hello).await;
    answer.assert_ok();
    assert!(answer.header("mcp-session-id").is_none() && answer.header("set-cookie").is_none());
    let result = body(&answer)["result"].clone();
    assert_eq!(result["protocolVersion"], "2025-11-25");
    assert!(result["capabilities"]["tools"].is_object() && result["instructions"].is_string());
    older(&app, token, json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" }))
        .await
        .assert_ok();
    let ready = older(
        &app,
        token,
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    ready.assert_status(202);
    assert_eq!(ready.text(), "");
    let listed = older(
        &app,
        token,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )
    .await;
    assert_eq!(body(&listed)["result"]["tools"][0]["name"], "store_info");
    let missing = older(
        &app,
        token,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "prompts/list" }),
    )
    .await;
    missing.assert_ok();
    assert_eq!(body(&missing)["error"]["code"], -32601);
    for method in ["get", "delete"] {
        let answer = if method == "get" {
            app.get(MCP).await
        } else {
            app.delete(MCP).await
        };
        answer.assert_status(405);
        answer.assert_header("allow", "POST");
    }
}

/// The probe tells whether the header with the token gets through.
#[laravel::test(app = create)]
async fn the_probe_tells_what_got_through(app: Application) {
    owner(&app).await;
    let with = app.get(PROBE).token("gp247-mcp-probe").await;
    assert_eq!(body(&with)["authorization_header"], true);
    let without = app.get(PROBE).await;
    assert_eq!(
        (&body(&without)["ok"], &body(&without)["authorization_header"]),
        (&json!(true), &json!(false))
    );
}

fn without_mcp() -> Application {
    configure().with_env("GP247_MCP_ROUTES", "false").create()
}

/// A server can be set up without MCP: neither the address nor the screens are there.
#[laravel::test(app = without_mcp)]
async fn a_server_can_do_without_it(app: Application) {
    setting("endpoint_enabled", "1").await;
    let boss = admin("boss", Some("administrator")).await;
    app.get(PROBE).await.assert_not_found();
    let screen = app.get("/gp247_admin/mcp/tokens").acting_as(&boss).await;
    assert_ne!(screen.status().as_u16(), 200);
}
