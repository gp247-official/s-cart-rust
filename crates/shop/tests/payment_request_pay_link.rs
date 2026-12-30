//! Feature-Test: an administrator issues a payment link for a request to collect — only while it still owes money —
//! the database never holds the token itself, the administrator can copy the link again, and issuing a new link
//! makes the old one stop working at once.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-public-pay-link

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::gateway_flow::issue_link;
use gp247_shop::payment_request::application::public_link::{LinkCipher, find_by_token, token_of};
use gp247_shop::payment_request::domain::rules::PaymentRule;
use laravel::db;
use laravel::testing::prelude::*;
use support::payment::{LEDGER, context, create_app_with_key, currencies, draft, new_request, nothing, reload};

#[laravel::test(app = create_app_with_key)]
async fn a_link_is_stored_hashed_and_encrypted_and_a_new_one_kills_the_old(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let cipher = laravel::resolve::<LinkCipher>().await.unwrap();
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "link")).await;

    let token = issue_link(&ctx, &cipher, &request, "admin-1").await.unwrap().unwrap();

    assert_eq!(token.len(), 43);
    let id = request.id;
    let raw = db::query!("SELECT COUNT(*) FROM gp247_payment_request WHERE id = {id} AND (public_token_hash = {token} OR public_token_enc LIKE '%' || {token}::text || '%')")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap_or(0);
    assert_eq!(raw, 0, "the database never holds the token itself");
    let stored = reload(id).await;
    assert_eq!(stored.public_token_hash.as_deref().map(str::len), Some(64));
    assert_eq!(
        token_of(&cipher, &stored).as_deref(),
        Some(token.as_str()),
        "the administrator can copy it again"
    );
    assert_eq!(find_by_token(&token).await.unwrap().map(|r| r.id), Some(id));

    let renewed = issue_link(&ctx, &cipher, &stored, "admin-1").await.unwrap().unwrap();
    assert_ne!(renewed, token);
    assert!(
        find_by_token(&token).await.unwrap().is_none(),
        "the old link stopped working"
    );
    assert_eq!(find_by_token(&renewed).await.unwrap().map(|r| r.id), Some(id));
    assert!(find_by_token("short").await.unwrap().is_none());
}

#[laravel::test(app = create_app_with_key)]
async fn only_a_request_to_collect_that_still_owes_money_gets_a_link(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let cipher = laravel::resolve::<LinkCipher>().await.unwrap();
    let out = new_request(&ctx, &draft(LEDGER, "out", "100", "USD", "link-out")).await;

    assert_eq!(
        issue_link(&ctx, &cipher, &out, "a").await.unwrap(),
        Err(PaymentRule::NotPayable)
    );
    assert!(reload(out.id).await.public_token_hash.is_none());
}
