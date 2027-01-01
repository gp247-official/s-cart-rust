//! Feature-Test: what stands between a request and the API — the owner's switches, the server's, the limit per caller, the
//! known applications — and how every refusal reads.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-admin-switch
// @aidlc-story US-CMP-api-error-contract
// @aidlc-story US-CMP-api-login-throttle
// @aidlc-story US-CMP-api-throttle-per-account
// @aidlc-story US-CMP-api-connection-key-hashing
// @aidlc-story US-CMP-api-package-route-registration
// @aidlc-story US-CMP-api-conditional-get
// @aidlc-adr ADR-compat-foundation-api-route-seam

#[path = "support/api.rs"]
mod api;
mod support;

use api::{PASSWORD, assert_refused, body, core, open_admin_api, token};
use gp247_core::compat_foundation::application::api::connections::{ConnectionInput, new_key, save};
use gp247_core::compat_foundation::application::api::switches::{ALL, CONNECTION_REQUIRED, CORE, FRONT, turn};
use gp247_core::compat_foundation::infrastructure::api::mount_api;
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

/// A crate with a route for everybody, one that breaks and one that answers nothing useful.
struct Shop;

impl ServiceProvider for Shop {
    fn register(&self, app: &mut Registrar) {
        mount_api(app, |api| {
            api.front(|route| {
                route.get("/hello", async || laravel::prelude::Json(json!({ "data": "hello" })));
                route.get("/broken", async || -> laravel::Result<String> {
                    Err(laravel::Error::msg("the table gp247_secret is missing"))
                });
            });
        });
    }
}

/// The core with [`Shop`].
fn with_shop() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(Shop);
        })
        .create()
}

/// The same with a small limit.
fn with_small_limit() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(Shop);
        })
        .with_env("GP247_API_THROTTLE", "3")
        .create()
}

/// The same on a server without the API.
fn without_api() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(Shop);
        })
        .with_env("GP247_API_MODE", "0")
        .create()
}

const HELLO: &str = "/api/v2/front/hello";

/// A new site answers visitors and keeps the administrators' API shut until the owner opens it.
#[laravel::test(app = with_shop)]
async fn a_new_site_keeps_the_administrators_api_shut(app: Application) {
    support::staff("owner").await;
    app.get(HELLO).await.assert_ok();
    let sign_in = json!({ "username": "owner", "password": PASSWORD });
    assert_refused(&app.post(core("/login")).json(&sign_in).await, 404, "api_disabled");
    open_admin_api().await;
    app.post(core("/login")).json(&sign_in).await.assert_ok();
}

/// A switch works from the next request on, for its own group only; the one for everything closes everything.
#[laravel::test(app = with_shop)]
async fn a_switch_closes_its_part_at_once(app: Application) {
    support::staff("owner").await;
    open_admin_api().await;
    let token = token(&app, "owner").await;
    let info = async || {
        app.get(core("/info"))
            .header("authorization", format!("Bearer {token}"))
            .await
    };
    turn(FRONT, false).await.expect("switch");
    assert_refused(&app.get(HELLO).await, 404, "api_disabled");
    info().await.assert_ok();
    turn(FRONT, true).await.expect("switch");
    turn(ALL, false).await.expect("switch");
    assert_refused(&app.get(HELLO).await, 404, "api_disabled");
    assert_refused(&info().await, 404, "api_disabled");
    assert!(!turn("api_unknown", true).await.expect("switch"), "nobody declared it");
    turn(ALL, true).await.expect("switch");
    turn(CORE, false).await.expect("switch");
    assert_refused(&info().await, 404, "api_disabled");
}

/// Without the API on the server there is no route, whatever the owner chose.
#[laravel::test(app = without_api)]
async fn a_server_without_the_api_has_no_route(app: Application) {
    open_admin_api().await;
    assert_refused(&app.get(HELLO).await, 404, "not_found");
    assert_refused(&app.get(core("/info")).await, 404, "not_found");
    assert!(!app.routes().iter().any(|route| route.uri.starts_with("/api/v2")));
}

/// Unknown addresses, wrong methods, missing fields and failures all read alike, and a failure tells nothing of the inside.
#[laravel::test(app = with_shop)]
async fn every_refusal_reads_the_same(app: Application) {
    open_admin_api().await;
    assert_refused(&app.get("/api/v2/front/nothing").await, 404, "not_found");
    assert_refused(&app.post(HELLO).await, 405, "method_not_allowed");
    let nobody = app.get(core("/info")).await;
    assert_refused(&nobody, 401, "unauthenticated");
    nobody.assert_header("www-authenticate", "Bearer");
    let empty = app.post(core("/login")).json(json!({})).await;
    assert_refused(&empty, 422, "validation_failed");
    let errors = &body(&empty)["errors"];
    assert!(
        errors["username"].is_array() && errors["password"].is_array(),
        "{errors}"
    );
    let broken = app.get("/api/v2/front/broken").await;
    assert_refused(&broken, 500, "server_error");
    assert!(!broken.text().contains("gp247_secret"), "{}", broken.text());
    broken.assert_header_present("x-request-id");
}

/// The application's own routes under `/api` keep the shape of the framework.
#[laravel::test(app = support::create)]
async fn other_routes_under_api_keep_their_shape(app: Application) {
    app.get("/api/missing")
        .await
        .assert_not_found()
        .assert_json(json!({ "message": "Not Found" }));
}

/// Guessing passwords through the API uses up the tries of the sign-in form as well.
#[laravel::test(app = support::create)]
async fn the_form_and_the_api_count_the_same_tries(app: Application) {
    support::staff("owner").await;
    open_admin_api().await;
    for _ in 0..5 {
        let wrong = app
            .post(core("/login"))
            .json(json!({ "username": "owner", "password": "guess" }))
            .await;
        assert_refused(&wrong, 401, "unauthenticated");
    }
    let right = json!({ "username": "owner", "password": PASSWORD });
    let refused = app.post(core("/login")).json(&right).await;
    assert_refused(&refused, 429, "too_many_attempts");
    refused.assert_header_present("retry-after");
    app.post("/gp247_admin/auth/login")
        .from("/gp247_admin/auth/login")
        .form([("username", "owner"), ("password", PASSWORD)])
        .await
        .assert_redirect_back_with_errors(&["username"]);
}

/// An account counts as one caller wherever it calls from; two accounts behind one address do not share a count.
#[laravel::test(app = with_small_limit)]
async fn the_limit_counts_accounts_not_addresses(app: Application) {
    app.freeze_time();
    app.freeze_time();
    for name in ["ada", "bob"] {
        support::staff(name).await;
    }
    open_admin_api().await;
    let sign_in = async |name: &str, ip: &str| {
        let answer = app
            .post(core("/login"))
            .with_ip(ip.parse::<std::net::IpAddr>().expect("an address"))
            .json(json!({ "username": name, "password": PASSWORD }))
            .await;
        api::text(&api::data(&answer), "access_token")
    };
    let (ada, bob) = (sign_in("ada", "192.0.2.1").await, sign_in("bob", "192.0.2.2").await);
    let info = async |token: &str, ip: &str| {
        app.get(core("/info"))
            .with_ip(ip.parse::<std::net::IpAddr>().expect("an address"))
            .header("authorization", format!("Bearer {token}"))
            .await
    };
    for (ip, left) in [("198.51.100.1", "2"), ("198.51.100.2", "1"), ("198.51.100.3", "0")] {
        info(&ada, ip)
            .await
            .assert_ok()
            .assert_header("x-ratelimit-limit", "3")
            .assert_header("x-ratelimit-remaining", left);
    }
    let refused = info(&ada, "198.51.100.4").await;
    assert_refused(&refused, 429, "too_many_attempts");
    refused.assert_header_present("retry-after");
    info(&bob, "198.51.100.1").await.assert_ok();
    app.travel(1.minute());
    info(&ada, "198.51.100.4").await.assert_ok();
}

/// A made-up token opens no count of its own: the address pays for it.
#[laravel::test(app = with_small_limit)]
async fn made_up_tokens_are_counted_by_address(app: Application) {
    app.freeze_time();
    app.freeze_time();
    open_admin_api().await;
    let guess = async |n: u32| {
        app.get(core("/info"))
            .header("authorization", format!("Bearer gp247_at_{n}"))
            .await
    };
    for n in 0..3 {
        assert_refused(&guess(n).await, 401, "unauthenticated");
    }
    assert_refused(&guess(3).await, 429, "too_many_attempts");
}

/// A connection the owner made, with its key.
async fn connection(name: &str, active: bool, expire: Option<&str>) -> String {
    let key = new_key();
    let input = ConnectionInput {
        description: "ERP".to_owned(),
        name: name.to_owned(),
        key: Some(key.clone()),
        expire: expire.map(|day| day.parse().expect("a date")),
        active,
    };
    save(None, &input).await.expect("save").expect("saved");
    key
}

/// When the owner asks for it, only applications they know get an answer.
#[laravel::test(app = with_shop)]
async fn only_known_applications_call_when_the_owner_says_so(app: Application) {
    let key = connection("erp", true, Some("2099-01-01")).await;
    let locked = connection("old", false, None).await;
    let expired = connection("past", true, Some("2020-01-01")).await;
    let call = async |name: &str, key: &str| app.get(HELLO).header("apiconnection", name).header("apikey", key).await;
    call("nobody", "nothing").await.assert_ok();
    turn(CONNECTION_REQUIRED, true).await.expect("switch");
    assert_refused(&app.get(HELLO).await, 401, "api_connection_invalid");
    assert_refused(&call("erp", "wrong").await, 401, "api_connection_invalid");
    assert_refused(&call("old", &locked).await, 401, "api_connection_invalid");
    assert_refused(&call("past", &expired).await, 401, "api_connection_invalid");
    call("erp", &key).await.assert_ok();
    let (stored, active) = (
        db::query!("SELECT string_agg(c::text, ' ') FROM gp247_api_connection c")
            .scalar::<String>()
            .await,
        db::query!("SELECT last_active IS NOT NULL FROM gp247_api_connection WHERE apiconnection = 'erp'")
            .scalar::<bool>()
            .await,
    );
    assert!(
        !stored.expect("read").expect("rows").contains(&key),
        "the key is readable"
    );
    assert_eq!(active.expect("read"), Some(true));
}

/// An answer that did not change is not sent twice; the answer tells browsers not to keep what is private.
#[laravel::test(app = with_shop)]
async fn an_unchanged_answer_is_not_sent_twice(app: Application) {
    let first = app.get(HELLO).await;
    first.assert_ok().assert_header_contains("cache-control", "private");
    let tag = first
        .headers()
        .get("etag")
        .expect("an ETag")
        .to_str()
        .expect("text")
        .to_owned();
    let again = app.get(HELLO).header("if-none-match", tag).await;
    again.assert_status(304);
    assert!(again.text().is_empty());
}

/// A browser signed in to the admin area is nobody to the API: a page of another site cannot act in its name.
#[laravel::test(app = with_shop)]
async fn the_api_takes_no_session_of_the_browser(app: Application) {
    support::staff("owner").await;
    open_admin_api().await;
    let signed_in = app
        .post("/gp247_admin/auth/login")
        .form([("username", "owner"), ("password", PASSWORD)])
        .await;
    signed_in.assert_redirect();
    let cookies: Vec<&str> = signed_in
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|cookie| cookie.to_str().ok()?.split(';').next())
        .collect();
    assert!(!cookies.is_empty());
    let answer = app.get(core("/info")).header("cookie", cookies.join("; ")).await;
    assert_refused(&answer, 401, "unauthenticated");
    assert!(answer.headers().get("set-cookie").is_none());
}

/// Without the settings nobody knows what the owner opened, so nothing is.
#[laravel::test(app = with_shop)]
async fn settings_that_cannot_be_read_open_nothing(app: Application) {
    app.get(HELLO).await.assert_ok();
    db::query!("ALTER TABLE gp247_admin_config RENAME TO gp247_admin_config_away")
        .statement()
        .await
        .expect("take the settings away");
    assert_refused(&app.get(HELLO).await, 500, "server_error");
}

/// The core with its screens and routes turned off by the application.
fn without_core_routes() -> Application {
    support::configure().with_env("GP247_CORE_ROUTES", "false").create()
}

/// An application with an admin area of its own keeps no door of the core's open that it cannot shut.
#[laravel::test(app = without_core_routes)]
async fn without_the_admin_area_of_the_core_nobody_signs_in_through_its_api(app: Application) {
    open_admin_api().await;
    let answer = app
        .post(core("/login"))
        .json(json!({ "username": "owner", "password": PASSWORD }))
        .await;
    assert_refused(&answer, 404, "not_found");
}

/// A network that goes on after many refusals is turned away before anything is looked up; what accounts ask is not held against it.
#[laravel::test(app = with_small_limit)]
async fn a_network_that_never_stops_costs_nothing(app: Application) {
    app.freeze_time();
    open_admin_api().await;
    support::staff("owner").await;
    let token = token(&app, "owner").await;
    for _ in 0..20 {
        app.get(core("/info")).token(&token).await;
    }
    for turn in 0..15 {
        let told = app.get(HELLO).token(format!("gp247_at_{turn}")).await;
        assert!(matches!(told.status().as_u16(), 200 | 429), "{}", told.text());
    }
    turn(ALL, false).await.expect("switch");
    assert_refused(&app.get(HELLO).await, 429, "too_many_attempts");
    assert_refused(&app.get(HELLO).with_ip([192, 0, 2, 9]).await, 404, "api_disabled");
}
