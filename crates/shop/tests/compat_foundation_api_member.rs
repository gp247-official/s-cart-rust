//! Feature-Test: a customer uses an application instead of the site — signs in and out, opens an account, gets back into
//! one, keeps their profile and address book, reads their orders — under the rules of the site's own pages.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-customer-register
// @aidlc-story US-CMP-api-customer-password-recovery
// @aidlc-story US-CMP-api-customer-profile
// @aidlc-story US-CMP-api-customer-address
// @aidlc-story US-CMP-api-customer-email-verification
// @aidlc-story US-CMP-api-session-management
// @aidlc-adr ADR-compat-foundation-api-token-model

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use api::{assert_described, assert_refused, body, core, data, open_admin_api, text};
use gp247_shop::storefront::application::customer_auth::account::find_account;
use gp247_shop::storefront::application::customer_auth::password_reset;
use gp247_shop::storefront::application::mail::AccountMailKind;
use laravel::db;
use laravel::hash::Password;
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::customer::{
    PASSWORD, configure, create, customer, customers_ready, is_signed_in, letter_link, lock, path_of, signed_in,
};
use support::storefront::{ROOT, setting};

const NEW_PASSWORD: &str = "Another-horse-77";

/// Path of a route of the shop's API.
fn front(path: &str) -> String {
    format!("/api/v2/front{path}")
}

/// Asks to sign `email` in with `password`.
async fn try_in(app: &Application, email: &str, password: &str) -> TestResponse {
    app.post(front("/login"))
        .json(json!({ "email": email, "password": password }))
        .await
}

/// The access token of `email`, signed in with [`PASSWORD`].
async fn token(app: &Application, email: &str) -> String {
    let answer = try_in(app, email, PASSWORD).await;
    answer.assert_ok();
    text(&data(&answer), "access_token")
}

/// The answer to `path` for the bearer of `token`.
async fn get(app: &Application, token: &str, path: &str) -> TestResponse {
    app.get(front(path)).token(token).await
}

/// Errors of a refused form, by field.
#[track_caller]
fn errors(answer: &TestResponse) -> Value {
    assert_refused(answer, 422, "validation_failed");
    body(answer)["errors"].clone()
}

/// The application with room for the calls of one test.
fn with_room() -> Application {
    configure().with_env("GP247_API_ACCOUNT_THROTTLE", "50").create()
}

/// A customer signs in, sees who they are, and signs out; the token is worth nothing afterwards.
#[laravel::test(app = create)]
async fn a_customer_signs_in_and_out(app: Application) {
    customers_ready().await;
    let ana = customer("ana@example.com").await;
    let answer = app
        .post(front("/login"))
        .json(json!({ "email": "ANA@example.com", "password": PASSWORD, "with_refresh": true, "device_name": "Phone" }))
        .await;
    answer.assert_ok().assert_header("cache-control", "no-store");
    let signed = data(&answer);
    assert_described(&signed, "SessionToken");
    assert_eq!(signed["scopes"], json!(["customer"]));
    let access = text(&signed, "access_token");
    let who = data(&get(&app, &access, "/info").await);
    assert_described(&who, "Customer");
    assert_eq!((&who["id"], &who["email"]), (&json!(ana), &json!("ana@example.com")));
    assert!(who.get("store_id").is_none() && !who.to_string().contains("$2"));
    let seen = db::query!("SELECT last_login_at IS NOT NULL FROM gp247_shop_customer WHERE id = {ana}")
        .scalar::<bool>()
        .await
        .expect("customer");
    assert_eq!(seen, Some(true));
    app.post(front("/logout")).token(&access).await.assert_ok();
    assert_refused(&get(&app, &access, "/info").await, 401, "unauthenticated");
    let renewed = app
        .post(front("/refresh"))
        .json(json!({ "refresh_token": signed["refresh_token"] }))
        .await;
    assert_refused(&renewed, 401, "refresh_token_invalid");
}

/// A wrong password, an unknown address and a locked account are one answer; a locked customer's tokens stop at once.
#[laravel::test(app = create)]
async fn a_locked_customer_is_out(app: Application) {
    customers_ready().await;
    let ana = customer("ana@example.com").await;
    let opened = app
        .post(front("/login"))
        .json(json!({ "email": "ana@example.com", "password": PASSWORD, "with_refresh": true }))
        .await;
    let opened = data(&opened);
    lock(&ana).await;
    assert_refused(
        &get(&app, &text(&opened, "access_token"), "/info").await,
        401,
        "unauthenticated",
    );
    let renewed = app
        .post(front("/refresh"))
        .json(json!({ "refresh_token": opened["refresh_token"] }))
        .await;
    assert_refused(&renewed, 401, "unauthenticated");
    let locked = try_in(&app, "ana@example.com", PASSWORD).await;
    let unknown = try_in(&app, "nobody@example.com", PASSWORD).await;
    assert_refused(&locked, 401, "unauthenticated");
    assert_eq!(body(&locked), body(&unknown));
}

/// A token opens the API of its own kind of account only.
#[laravel::test(app = create)]
async fn customers_and_administrators_do_not_open_each_others_api(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    support::admin::admin("amy", Some("administrator")).await;
    open_admin_api().await;
    let (ana, amy) = (token(&app, "ana@example.com").await, api::token(&app, "amy").await);
    assert_refused(&app.get(core("/info")).token(&ana).await, 401, "unauthenticated");
    assert_refused(&app.get(core("/order/list")).token(&ana).await, 401, "unauthenticated");
    assert_refused(&get(&app, &amy, "/info").await, 401, "unauthenticated");
    for path in [
        "/info",
        "/member/profile",
        "/member/sessions",
        "/member/address/list",
        "/member/order/list",
    ] {
        assert_refused(&app.get(front(path)).await, 401, "unauthenticated");
    }
}

/// A customer sees the devices they are signed in on and signs one of them out, never one of somebody else.
#[laravel::test(app = create)]
async fn a_customer_sees_and_ends_their_sessions(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    customer("bob@example.com").await;
    let (first, second, bob) = (
        token(&app, "ana@example.com").await,
        token(&app, "ana@example.com").await,
        token(&app, "bob@example.com").await,
    );
    let list = data(&get(&app, &second, "/member/sessions").await);
    let list = list.as_array().expect("sessions");
    assert_eq!(list.len(), 2);
    let other = list
        .iter()
        .find(|session| session["current"] == false)
        .expect("the other");
    let path = front(&format!("/member/sessions/{}", text(other, "id")));
    assert_refused(&app.delete(&path).token(&bob).await, 404, "not_found");
    app.delete(&path).token(&second).await.assert_ok();
    assert_refused(&get(&app, &first, "/info").await, 401, "unauthenticated");
    assert_refused(&app.delete(&path).token(&second).await, 404, "not_found");
}

/// Registering opens an account with the rules of the register page, signs it in and welcomes it.
#[laravel::test(app = with_room)]
async fn an_application_opens_an_account(app: Application) {
    customers_ready().await;
    setting("welcome_customer", "1").await;
    let mail = mail::fake();
    let sent = json!({
        "first_name": "Kim", "last_name": "Vo", "email": "kim@example.com", "address1": "2 Side St", "country": "US",
        "password": NEW_PASSWORD, "password_confirmation": NEW_PASSWORD, "device_name": "Tablet",
        "status": 0, "group": 9, "store_id": "x", "id": "CUS-mine"
    });
    let answer = app.post(front("/register")).json(&sent).await;
    assert_eq!(answer.status().as_u16(), 201, "{}", answer.text());
    let opened = data(&answer);
    assert_described(&opened, "FrontRegisterResult");
    let kim = &opened["customer"];
    assert_eq!(
        (&kim["email"], &kim["status"], &kim["group"]),
        (&json!("kim@example.com"), &json!(1), &json!(1))
    );
    assert_ne!(kim["id"], "CUS-mine");
    assert_eq!(kim["default_address"]["address1"], "2 Side St");
    get(&app, &text(&opened, "access_token"), "/info").await.assert_ok();
    assert!(letter_link(&mail, AccountMailKind::Welcome).is_some());
    let taken = errors(&app.post(front("/register")).json(&sent).await);
    assert!(taken["email"][0].is_string(), "{taken}");
}

/// What is missing is named, and nothing is opened.
#[laravel::test(app = with_room)]
async fn a_half_filled_registration_is_refused_by_field(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let refused = async |sent: Value| errors(&app.post(front("/register")).json(&sent).await);
    let nothing = refused(json!({})).await;
    for field in ["first_name", "email", "password"] {
        assert!(nothing[field][0].is_string(), "{field}: {nothing}");
    }
    let differs = refused(json!({ "first_name": "Kim", "email": "kim@example.com", "address1": "2 Side St", "country": "US", "password": NEW_PASSWORD, "password_confirmation": "other" })).await;
    assert!(differs["password_confirmation"][0].is_string(), "{differs}");
    let probe = refused(json!({ "email": "ana@example.com" })).await;
    assert!(
        probe.get("email").is_none(),
        "a half-filled form does not tell who has an account: {probe}"
    );
    let customers = db::query!("SELECT COUNT(*) FROM gp247_shop_customer")
        .scalar::<i64>()
        .await
        .expect("count");
    assert_eq!(customers, Some(1));
}

/// One network opens a few accounts a minute, whatever it sends.
#[laravel::test(app = create)]
async fn accounts_are_not_opened_by_the_dozen(app: Application) {
    customers_ready().await;
    for _ in 0..5 {
        app.post(front("/password/forgot"))
            .json(json!({ "email": "x@example.com" }))
            .await
            .assert_ok();
    }
    let refused = app.post(front("/register")).json(json!({})).await;
    assert_refused(&refused, 429, "too_many_attempts");
    refused.assert_header_present("retry-after");
}

/// Asking for a link never tells who has an account; the link sets a password once and ends every session.
#[laravel::test(app = with_room)]
async fn a_forgotten_password_is_replaced(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let old = token(&app, "ana@example.com").await;
    let mail = mail::fake();
    let ask = async |email: &str| {
        let answer = app
            .post(front("/password/forgot"))
            .json(json!({ "email": email }))
            .await;
        answer.assert_ok();
        data(&answer)
    };
    assert_eq!(ask("nobody@example.com").await, json!({ "sent": true }));
    assert!(letter_link(&mail, AccountMailKind::Reset).is_none());
    assert_eq!(ask("ana@example.com").await, json!({ "sent": true }));
    let link = path_of(&letter_link(&mail, AccountMailKind::Reset).expect("a letter"));
    let key = link
        .split('?')
        .next()
        .and_then(|path| path.rsplit('/').next())
        .expect("a key")
        .trim_end_matches(".html")
        .to_owned();
    let reset = async |key: &str, email: &str, password: &str| {
        app.post(front("/password/reset"))
            .json(json!({ "email": email, "token": key, "password": password, "password_confirmation": password }))
            .await
    };
    assert!(errors(&reset("wrong", "ana@example.com", NEW_PASSWORD).await)["token"][0].is_string());
    assert!(errors(&reset(&key, "bob@example.com", NEW_PASSWORD).await)["token"][0].is_string());
    assert!(errors(&reset(&key, "ana@example.com", "short").await)["password"][0].is_string());
    let done = reset(&key, "ana@example.com", NEW_PASSWORD).await;
    done.assert_ok();
    assert_eq!(data(&done), json!({ "reset": true }));
    assert_refused(&get(&app, &old, "/info").await, 401, "unauthenticated");
    try_in(&app, "ana@example.com", NEW_PASSWORD).await.assert_ok();
    assert!(
        errors(&reset(&key, "ana@example.com", PASSWORD).await)["token"][0].is_string(),
        "once"
    );
}

/// Somebody trying links is stopped by the limit of their network, and keeps the owner neither from signing in nor from using
/// a right link.
#[laravel::test(app = create)]
async fn guessing_links_is_limited_and_locks_nobody_out(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let guess = async |ip: &str| {
        app.post(front("/password/reset"))
            .with_ip(ip.parse::<std::net::IpAddr>().expect("an address"))
            .json(json!({ "email": "ana@example.com", "token": "guess", "password": NEW_PASSWORD, "password_confirmation": NEW_PASSWORD }))
            .await
    };
    for _ in 0..5 {
        errors(&guess("192.0.2.1").await);
    }
    assert_refused(&guess("192.0.2.1").await, 429, "too_many_attempts");
    for host in 2..40 {
        errors(&guess(&format!("192.0.2.{host}")).await);
    }
    try_in(&app, "ana@example.com", PASSWORD).await.assert_ok();
}

/// The profile tells the state of the address of e-mail; the link is sent again only while the store asks for it.
#[laravel::test(app = with_room)]
async fn an_application_asks_for_the_confirmation_link(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let ana = token(&app, "ana@example.com").await;
    let mail = mail::fake();
    let ask = async || data(&app.post(front("/member/email/verify")).token(&ana).await);
    assert_eq!(ask().await, json!({ "sent": false }));
    setting("customer_verify", "1").await;
    let profile = data(&get(&app, &ana, "/member/profile").await);
    assert_described(&profile, "CustomerProfile");
    assert_eq!(
        (&profile["email_verified"], &profile["email_verification_required"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(ask().await, json!({ "sent": true }));
    let link = letter_link(&mail, AccountMailKind::Verify).expect("a letter");
    app.get(path_of(&link)).await.assert_status(303);
    let profile = data(&get(&app, &ana, "/member/profile").await);
    assert_eq!(
        (&profile["email_verified"], &profile["email_verification_required"]),
        (&json!(true), &json!(false))
    );
}

/// A field that is not sent stays, one sent blank is cleared, one that is required must be sent; the address signed in with
/// and the group are not the customer's to change.
#[laravel::test(app = create)]
async fn a_customer_changes_their_profile(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    for (key, value) in [
        ("customer_last_name", "1"),
        ("customer_phone", "1"),
        ("customer_company", "1"),
        ("customer_address2", "1"),
    ] {
        setting(key, value).await;
    }
    db::query!(
        "UPDATE gp247_shop_customer SET phone = '0901234567', company = 'Mill', address2 = 'Floor 2' WHERE id = {id}"
    )
    .update()
    .await
    .expect("customer");
    let ana = token(&app, "ana@example.com").await;
    let put = async |sent: Value| app.put(front("/member/profile")).token(&ana).json(&sent).await;
    let answer = put(json!({ "first_name": "Anna", "address1": "9 New St", "country": "US", "company": "", "email": "evil@example.com", "group": 5, "status": 0 })).await;
    answer.assert_ok();
    let profile = data(&answer);
    assert_described(&profile, "CustomerProfile");
    assert_eq!(
        (&profile["first_name"], &profile["address1"]),
        (&json!("Anna"), &json!("9 New St"))
    );
    assert_eq!(
        (&profile["last_name"], &profile["phone"], &profile["address2"]),
        (&json!("Lee"), &json!("0901234567"), &json!("Floor 2")),
        "not sent"
    );
    assert_eq!(profile["company"], Value::Null, "sent blank");
    assert_eq!(
        (&profile["email"], &profile["group"], &profile["status"]),
        (&json!("ana@example.com"), &json!(1), &json!(1))
    );
    assert!(errors(&put(json!({ "address1": "9 New St", "country": "US" })).await)["first_name"][0].is_string());
    let wrong =
        errors(&put(json!({ "first_name": "Anna", "address1": "", "country": "US", "phone": "call me" })).await);
    assert!(wrong["phone"][0].is_string(), "{wrong}");
}

/// A new password keeps the application that set it signed in and nobody else, browsers included.
#[laravel::test(app = create)]
async fn a_new_password_ends_every_other_session(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let browser = signed_in(&app, "ana@example.com").await;
    let (here, there) = (
        token(&app, "ana@example.com").await,
        token(&app, "ana@example.com").await,
    );
    let put = async |old: &str, new: &str| {
        app.put(front("/member/password"))
            .token(&here)
            .json(json!({ "password_old": old, "password": new, "password_confirmation": new }))
            .await
    };
    assert!(errors(&put("wrong", NEW_PASSWORD).await)["password_old"][0].is_string());
    assert!(errors(&put(PASSWORD, "").await)["password"][0].is_string());
    get(&app, &there, "/info").await.assert_ok();
    let done = put(PASSWORD, NEW_PASSWORD).await;
    done.assert_ok();
    assert_eq!(data(&done), json!({ "changed": true }));
    get(&app, &here, "/info").await.assert_ok();
    assert_eq!(
        data(&get(&app, &here, "/member/sessions").await)
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    assert_refused(&get(&app, &there, "/info").await, 401, "unauthenticated");
    assert!(!is_signed_in(&app, &browser).await);
    try_in(&app, "ana@example.com", NEW_PASSWORD).await.assert_ok();
}

/// The current password is not guessed through an open application.
#[laravel::test(app = create)]
async fn guesses_at_the_current_password_are_limited(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let ana = token(&app, "ana@example.com").await;
    let guess = async || {
        app.put(front("/member/password"))
            .token(&ana)
            .json(json!({ "password_old": "guess", "password": NEW_PASSWORD, "password_confirmation": NEW_PASSWORD }))
            .await
    };
    for _ in 0..5 {
        errors(&guess().await);
    }
    assert_refused(&guess().await, 429, "too_many_attempts");
}

/// A customer keeps their own address book and never sees another one.
#[laravel::test(app = create)]
async fn a_customer_keeps_their_address_book(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    customer("bob@example.com").await;
    let (ana, bob) = (
        token(&app, "ana@example.com").await,
        token(&app, "bob@example.com").await,
    );
    let book = async |token: &str| data(&get(&app, token, "/member/address/list").await);
    let first = book(&ana).await[0].clone();
    assert_described(&first, "CustomerAddress");
    assert_eq!(first["is_default"], true);

    let added = app
        .post(front("/member/address"))
        .token(&ana)
        .json(json!({ "first_name": "Ana", "address1": "Office 5", "country": "US", "default": true }))
        .await;
    assert_eq!(added.status().as_u16(), 201, "{}", added.text());
    let office = data(&added);
    assert_described(&office, "CustomerAddress");
    assert_eq!(
        (&office["address1"], &office["is_default"]),
        (&json!("Office 5"), &json!(true))
    );
    assert_eq!(book(&ana).await.as_array().map(Vec::len), Some(2));

    let (home, office) = (
        front(&format!("/member/address/{}", text(&first, "id"))),
        front(&format!("/member/address/{}", text(&office, "id"))),
    );
    let change = json!({ "first_name": "Ana", "address1": "Office 6", "country": "US" });
    assert_refused(&app.put(&office).token(&bob).json(&change).await, 404, "not_found");
    assert_refused(&app.delete(&office).token(&bob).await, 404, "not_found");
    assert_refused(
        &app.put(front("/member/address/%00")).token(&ana).json(&change).await,
        404,
        "not_found",
    );
    let changed = app.put(&office).token(&ana).json(&change).await;
    changed.assert_ok();
    assert_eq!(
        (&data(&changed)["address1"], &data(&changed)["is_default"]),
        (&json!("Office 6"), &json!(true))
    );
    assert!(errors(&app.put(&office).token(&ana).json(json!({ "first_name": "" })).await)["first_name"][0].is_string());

    let kept = errors(&app.delete(&office).token(&ana).await);
    assert!(
        kept["address"][0].as_str().is_some_and(|told| told.contains("default")),
        "{kept}"
    );
    app.delete(&home).token(&ana).await.assert_ok();
    assert_eq!(book(&ana).await.as_array().map(Vec::len), Some(1));
}

/// A book has an end.
#[laravel::test(app = create)]
async fn an_address_book_has_an_end(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let ana = token(&app, "ana@example.com").await;
    db::query!("INSERT INTO gp247_shop_customer_address (id, customer_id, first_name) SELECT 'CAD-' || g, {id}, 'Ana' FROM generate_series(1, 49) AS g").insert().await.expect("addresses");
    let more = app
        .post(front("/member/address"))
        .token(&ana)
        .json(json!({ "first_name": "Ana", "address1": "One more", "country": "US" }))
        .await;
    assert!(errors(&more)["address"][0].is_string());
}

/// A customer reads their own orders without what the shop notes about the visit.
#[laravel::test(app = create)]
async fn a_customer_reads_their_own_orders(app: Application) {
    customers_ready().await;
    let (ana_id, bob_id) = (customer("ana@example.com").await, customer("bob@example.com").await);
    let shirt = support::storefront::product(ROOT, "shirt", "Shirt", "20").await;
    for (order, owner) in [("O-1", &ana_id), ("O-2", &ana_id), ("O-3", &bob_id)] {
        support::order::order(ROOT, order, if order == "O-2" { 3 } else { 1 }, &[(&shirt, "2", "20")]).await;
        db::query!("UPDATE gp247_shop_order SET customer_id = {owner}, ip = '10.0.0.9' WHERE id = {order}")
            .update()
            .await
            .expect("owner");
    }
    let ana = token(&app, "ana@example.com").await;
    let list = body(&get(&app, &ana, "/member/order/list?sort=-created_at").await);
    assert_eq!(list["meta"]["total"], 2);
    let done = body(&get(&app, &ana, "/member/order/list?filter[status]=3").await);
    assert_eq!(
        (done["data"].as_array().map(Vec::len), &done["data"][0]["id"]),
        (Some(1), &json!("O-2"))
    );
    let order = data(&get(&app, &ana, "/member/order/detail/O-1").await);
    assert_described(&order, "Order");
    assert_eq!((&order["total"], &order["details"][0]["qty"]), (&json!(40), &json!(2)));
    for kept in ["ip", "user_agent", "domain", "transaction", "histories"] {
        assert!(order.get(kept).is_none(), "{kept}");
    }
    assert_refused(&get(&app, &ana, "/member/order/detail/O-3").await, 404, "not_found");
    for query in [
        "filter[customer_id]=x",
        "include=histories",
        "q=O-3",
        "fields[order]=ip",
    ] {
        errors(&get(&app, &ana, &format!("/member/order/list?{query}")).await);
    }
}

/// An address the site let in signs in as well, however unusual.
#[laravel::test(app = create)]
async fn an_unusual_address_signs_in(app: Application) {
    customers_ready().await;
    customer("foo..bar@docomo.example").await;
    try_in(&app, "foo..bar@docomo.example", PASSWORD).await.assert_ok();
}

/// A list or an object where one value belongs is refused, and clears nothing.
#[laravel::test(app = create)]
async fn a_value_of_the_wrong_shape_clears_nothing(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    setting("customer_phone", "1").await;
    db::query!("UPDATE gp247_shop_customer SET phone = '0901234567' WHERE id = {id}")
        .update()
        .await
        .expect("phone");
    let ana = token(&app, "ana@example.com").await;
    for shape in [json!(["1"]), json!({ "n": "1" })] {
        let sent = json!({ "first_name": "Ana", "address1": "1 Main St", "country": "US", "phone": shape });
        let answer = app.put(front("/member/profile")).token(&ana).json(sent).await;
        assert!(errors(&answer)["phone"][0].is_string());
    }
    let fields = json!({ "first_name": "Ana", "address1": "1 Main St", "country": "US", "fields": "size" });
    let answer = app.put(front("/member/profile")).token(&ana).json(fields).await;
    assert!(errors(&answer)["fields"][0].is_string());
    let profile = data(&get(&app, &ana, "/member/profile").await);
    assert_eq!(profile["phone"], "0901234567");
}

/// Adds custom field `code` of customers.
async fn custom_field(code: &str, required: i16) {
    let id = format!("CF-{code}");
    db::query!("INSERT INTO gp247_admin_custom_field (id, type, code, name, required, status, option, \"default\") VALUES ({id}, 'gp247_shop_customer', {code}, {code}, {required}, 1, 'text', '')")
        .insert()
        .await
        .expect("custom field");
}

/// The shop's own fields are sent under `fields`; one that is not sent keeps its answer, one that must be given is asked for.
#[laravel::test(app = with_room)]
async fn the_shops_own_fields_are_kept(app: Application) {
    customers_ready().await;
    custom_field("size", 0).await;
    custom_field("source", 1).await;
    let account = |fields: Value| {
        json!({ "first_name": "Kim", "email": "kim@example.com", "address1": "2 Side St", "country": "US",
                "password": NEW_PASSWORD, "password_confirmation": NEW_PASSWORD, "fields": fields })
    };
    let refused = app.post(front("/register")).json(account(json!({ "size": "M" }))).await;
    assert!(errors(&refused)["fields.source"][0].is_string());
    let opened = app
        .post(front("/register"))
        .json(account(json!({ "size": "M", "source": "friend" })))
        .await;
    assert_eq!(opened.status().as_u16(), 201, "{}", opened.text());
    let kim = text(&data(&opened), "access_token");
    let answers = async || {
        db::query!("SELECT f.code || '=' || COALESCE(d.text, '') FROM gp247_admin_custom_field_detail d JOIN gp247_admin_custom_field f ON f.id = d.custom_field_id ORDER BY f.code")
            .select_as::<String>()
            .await
            .expect("answers")
    };
    let put = async |sent: Value| app.put(front("/member/profile")).token(&kim).json(sent).await;
    let profile =
        json!({ "first_name": "Kim", "address1": "2 Side St", "country": "US", "fields": { "source": "ad" } });
    put(profile).await.assert_ok();
    assert_eq!(answers().await, ["size=M", "source=ad"], "the one not sent stays");
    let missing = put(json!({ "first_name": "Kim", "address1": "2 Side St", "country": "US" })).await;
    assert!(errors(&missing)["fields.source"][0].is_string());
    assert_eq!(answers().await, ["size=M", "source=ad"]);
}

/// The customer application with providers of address lists.
fn with_address_lists() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(support::address::TestAddressProviders);
        })
        .create()
}

/// The parts of a place picked from a list keep their codes when an application changes something else, or one part of it.
#[laravel::test(app = with_address_lists)]
async fn an_address_keeps_its_codes(app: Application) {
    customers_ready().await;
    support::address::countries().await;
    support::address::show_fields(&[
        ("country", false),
        ("city", false),
        ("ward", false),
        ("address1", false),
    ])
    .await;
    customer("ana@example.com").await;
    let ana = token(&app, "ana@example.com").await;
    let sent = json!({ "first_name": "Ana", "address1": "1 Hang Bai", "country": "VN", "city_code": "01", "ward_code": "00004" });
    let added = app.post(front("/member/address")).token(&ana).json(sent).await;
    assert_eq!(added.status().as_u16(), 201, "{}", added.text());
    let added = data(&added);
    assert_eq!(
        (&added["city"], &added["ward"]),
        (&json!("Thành phố Hà Nội"), &json!("Phường Ba Đình"))
    );
    let id = text(&added, "id");
    let codes = async || {
        let meta = db::query!("SELECT COALESCE(address_meta, '') FROM gp247_shop_customer_address WHERE id = {id}")
            .scalar::<String>()
            .await
            .expect("address")
            .expect("address");
        (
            meta.contains("\"01\""),
            meta.contains("\"00004\""),
            meta.contains("\"00008\""),
        )
    };
    assert_eq!(codes().await, (true, true, false));
    let path = front(&format!("/member/address/{id}"));
    let put = async |sent: Value| app.put(&path).token(&ana).json(sent).await;
    let moved = put(json!({ "first_name": "Ana", "address1": "9 Hang Bai" })).await;
    moved.assert_ok();
    assert_eq!(
        (&data(&moved)["address1"], &data(&moved)["ward"]),
        (&json!("9 Hang Bai"), &json!("Phường Ba Đình"))
    );
    assert_eq!(codes().await, (true, true, false), "nothing of the place was sent");
    let ward = put(json!({ "first_name": "Ana", "address1": "9 Hang Bai", "ward_code": "00008" })).await;
    ward.assert_ok();
    assert_eq!(
        (&data(&ward)["city"], &data(&ward)["ward"]),
        (&json!("Thành phố Hà Nội"), &json!("Phường Ngọc Hà"))
    );
    assert_eq!(codes().await, (true, false, true), "the part not sent goes along");
}

/// Somebody who knew the old password cannot undo the new one the owner set while their request was on its way.
#[laravel::test(app = create)]
async fn a_password_replaced_meanwhile_is_not_overwritten(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let before = find_account(&id).await.expect("account").expect("account");
    let session = token(&app, "ana@example.com").await;
    let current = data(&get(&app, &session, "/member/sessions").await)[0]["id"]
        .as_str()
        .expect("session")
        .to_owned();
    let (new, stolen) = (Password::from(NEW_PASSWORD), Password::from("Stolen-horse-88"));
    let owner = password_reset::change(&before, &new, &new, None)
        .await
        .expect("changed");
    assert!(owner.is_ok());
    for keep in [None, Some(current.as_str())] {
        let late = password_reset::change(&before, &stolen, &stolen, keep)
            .await
            .expect("answered");
        assert!(late.is_err(), "keeping {keep:?}");
    }
    try_in(&app, "ana@example.com", NEW_PASSWORD).await.assert_ok();
    assert_refused(&get(&app, &session, "/info").await, 401, "unauthenticated");
}

/// The session that set the new password renews its tokens afterwards; the others do not.
#[laravel::test(app = create)]
async fn only_the_kept_session_is_renewed_after_a_new_password(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let open = async || {
        let sent = json!({ "email": "ana@example.com", "password": PASSWORD, "with_refresh": true });
        data(&app.post(front("/login")).json(sent).await)
    };
    let (here, there) = (open().await, open().await);
    app.put(front("/member/password"))
        .token(text(&here, "access_token"))
        .json(json!({ "password_old": PASSWORD, "password": NEW_PASSWORD, "password_confirmation": NEW_PASSWORD }))
        .await
        .assert_ok();
    let renew = async |session: &Value| {
        app.post(front("/refresh"))
            .json(json!({ "refresh_token": session["refresh_token"] }))
            .await
    };
    let renewed = renew(&here).await;
    renewed.assert_ok();
    get(&app, &text(&data(&renewed), "access_token"), "/info")
        .await
        .assert_ok();
    assert_refused(&renew(&there).await, 401, "refresh_token_invalid");
}
