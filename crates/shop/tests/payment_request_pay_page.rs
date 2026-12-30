//! Feature-Test: a payer opens the payment link and sees who is paid, how much is still owed and for what — never the
//! party's e-mail or phone — chooses a gateway and is sent to it; a wrong token, a request to pay out and a request
//! served by another store's domain all answer the same 404, paid / cancelled requests say so, and the page is
//! rate-limited.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-public-pay-page

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::gateway_flow::issue_link;
use gp247_shop::payment_request::application::ledger::{ManualEntry, record_manual};
use gp247_shop::payment_request::application::public_link::LinkCipher;
use gp247_shop::payment_request::application::records::RequestRow;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::payment::{
    FAKE_PAY, LEDGER, calls, context, create_app_with_key, currencies, draft, new_request, nothing, reload,
};

/// A request of `direction` with a link; returns the request and its token.
async fn linked(direction: &str, marker: &str) -> (RequestRow, String) {
    let ctx = context(nothing()).await;
    let cipher = laravel::resolve::<LinkCipher>().await.unwrap();
    let request = new_request(&ctx, &draft(LEDGER, "in", "150000", "VND", marker)).await;
    let token = issue_link(&ctx, &cipher, &request, "admin-1").await.unwrap().unwrap();
    if direction == "out" {
        let id = request.id;
        db::query!("UPDATE gp247_payment_request SET direction = 'out' WHERE id = {id}")
            .update()
            .await
            .unwrap();
    }
    (reload(request.id).await, token)
}

#[laravel::test(app = create_app_with_key)]
async fn the_payer_sees_what_to_pay_without_private_details_and_chooses_a_gateway(app: Application) {
    assert_test_database().await;
    currencies().await;
    let (request, token) = linked("in", "pay-page").await;

    let response = app.get(format!("/pay/{token}")).await;
    let page = response.assert_ok();
    let html = page.text();
    assert!(html.contains("data-testid=\"payment-request-pay-summary\""));
    assert!(
        html.contains("150000 VND"),
        "amount still owed in the currency precision"
    );
    assert!(html.contains("Ana Payer") && html.contains("Deposit"));
    assert!(
        !html.contains("ana@example.com") && !html.contains("0900000000"),
        "no e-mail, no phone"
    );
    assert!(html.contains("noindex"));
    assert!(
        html.contains(&format!("value=\"{FAKE_PAY}\"")),
        "a gateway that collects is offered"
    );
    assert!(
        !html.contains("value=\"manual\""),
        "money by hand is not a payment method"
    );
    page.assert_header("referrer-policy", "no-referrer");

    let sent = app
        .post(format!("/pay/{token}"))
        .json(json!({ "gateway": FAKE_PAY }))
        .await;
    sent.assert_status(303);
    assert!(
        sent.header("location")
            .unwrap_or_default()
            .starts_with("https://pay.example/session/")
    );
    let after = reload(request.id).await;
    assert_eq!(after.gateway.as_deref(), Some(FAKE_PAY));
    assert_eq!(after.gateway_ref.as_deref(), Some("cs_pay-page"));

    let twice = app
        .post(format!("/pay/{token}"))
        .json(json!({ "gateway": "CollectOnly" }))
        .await;
    twice.assert_status(303);
    assert_eq!(
        calls("pay-page", "collect"),
        1,
        "no second session while the first is awaited"
    );
    assert_eq!(reload(request.id).await.gateway.as_deref(), Some(FAKE_PAY));
    let again = app.get(format!("/pay/{token}")).await;
    let waiting = again.assert_ok().text();
    assert!(
        waiting.contains("data-state=\"awaiting\""),
        "back from the gateway, waiting for its confirmation"
    );
}

#[laravel::test(app = create_app_with_key)]
async fn choosing_money_by_hand_or_an_unknown_gateway_never_calls_a_gateway(app: Application) {
    assert_test_database().await;
    currencies().await;
    let (request, token) = linked("in", "pay-manual").await;

    for gateway in ["manual", "Nope"] {
        app.post(format!("/pay/{token}"))
            .json(json!({ "gateway": gateway }))
            .await
            .assert_status(303);
    }

    assert_eq!(calls("pay-manual", "collect"), 0);
    assert_eq!(reload(request.id).await.gateway, None);
}

#[laravel::test(app = create_app_with_key)]
async fn a_wrong_token_a_request_to_pay_out_and_another_store_answer_the_same_not_found(app: Application) {
    assert_test_database().await;
    currencies().await;
    let (_, out_token) = linked("out", "pay-out").await;
    let (other, other_token) = linked("in", "pay-other").await;
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status)
         VALUES ('STO-01JFAKE0000000000000000002', 'other', 'other.example', 'en', 'USD', 1)"
    )
    .insert()
    .await
    .unwrap();
    let id = other.id;
    db::query!("UPDATE gp247_payment_request SET store_id = 'STO-01JFAKE0000000000000000002' WHERE id = {id}")
        .update()
        .await
        .unwrap();

    let wrong = app.get("/pay/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA").await;
    wrong.assert_not_found();
    let wrong_body = wrong.text();
    for token in [out_token.as_str(), other_token.as_str(), "short"] {
        let answer = app.get(format!("/pay/{token}")).await;
        answer.assert_not_found();
        assert_eq!(answer.text(), wrong_body, "nothing tells the reasons apart");
    }
    app.post(format!("/pay/{out_token}"))
        .json(json!({ "gateway": FAKE_PAY }))
        .await
        .assert_not_found();
}

#[laravel::test(app = create_app_with_key)]
async fn a_paid_request_says_so_and_offers_no_gateway(app: Application) {
    assert_test_database().await;
    currencies().await;
    let (request, token) = linked("in", "pay-done").await;
    let ctx = context(nothing()).await;
    let entry = ManualEntry {
        amount: "150000".into(),
        ..ManualEntry::default()
    };
    record_manual(&ctx, &request, &entry, "admin-1").await.unwrap().unwrap();

    let response = app.get(format!("/pay/{token}")).await;
    let html = response.assert_ok().text();

    assert!(html.contains("data-state=\"settled\""));
    assert!(!html.contains("payment-request-pay-submit"));
}

#[laravel::test(app = create_app_with_key)]
async fn the_payment_page_is_rate_limited(app: Application) {
    assert_test_database().await;
    let mut limited = false;
    for _ in 0..31 {
        if app
            .get("/pay/BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB")
            .await
            .status()
            == 429
        {
            limited = true;
            break;
        }
    }
    assert!(limited, "more than 30 requests a minute are refused");
}
