//! Feature-Test: administrators run payment requests from one screen — list and filter, create, open the detail,
//! record money received, cancel a request without money — and money going out (paying by hand, refunding) needs the
//! separate pay-out permission, refused by the server even when the screen permission is held.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-admin-screen
// @aidlc-story US-payment-request-public-pay-link

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::records::movements_of;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, owner};
use support::payment::{admin_create, currencies, staff};

const SCREEN: &str = "/gp247_admin/payment_request";

/// Id of the newest request.
async fn newest() -> i64 {
    db::query!("SELECT COALESCE(MAX(id), 0) FROM gp247_payment_request")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap_or(0)
}

/// Form of a request.
fn form(direction: &str, amount: &str) -> serde_json::Value {
    json!({
        "direction": direction, "purpose": "test.ledger", "amount": amount, "currency": "USD",
        "party_name": "Ana Payer", "party_email": "ana@example.com", "description": "Deposit",
    })
}

#[laravel::test(app = admin_create)]
async fn an_administrator_creates_a_request_then_records_money_received(app: Application) {
    assert_test_database().await;
    currencies().await;
    let owner = owner().await;

    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "100"))
        .await
        .assert_redirect();
    let id = newest().await;
    assert!(id > 0, "the request was saved");

    let page = app
        .get(format!("{SCREEN}/{id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::payment/Request");
    page.equals("request.row.amount", "100.00")
        .equals("request.displayStatus", "open")
        .equals("request.locked", false)
        .equals("canSettleOut", true);

    app.post(format!("{SCREEN}/{id}/manual"))
        .acting_as(&owner)
        .json(json!({ "amount": "40", "reference": "UNC-9" }))
        .await
        .assert_redirect();
    assert_eq!(movements_of(id).await.unwrap().len(), 1);

    let list = app
        .get(format!("{SCREEN}?status=partially_settled"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&list, "shop::payment/Requests");
    list.has_count("rows.data", 1)
        .equals("rows.data.0.creator", "Admin owner");
    let none = app
        .get(format!("{SCREEN}?status=settled"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    none.has_count("rows.data", 0);
}

#[laravel::test(app = admin_create)]
async fn the_screen_permission_does_not_allow_money_out(app: Application) {
    assert_test_database().await;
    currencies().await;
    let clerk = staff("clerk", &["payment.request"]).await;

    app.post(SCREEN)
        .acting_as(&clerk)
        .json(form("out", "20"))
        .await
        .assert_redirect();
    let out = newest().await;
    let page = app
        .get(format!("{SCREEN}/{out}"))
        .acting_as(&clerk)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("canSettleOut", false);

    app.post(format!("{SCREEN}/{out}/manual"))
        .acting_as(&clerk)
        .json(json!({ "amount": "20" }))
        .await
        .assert_forbidden();
    assert!(movements_of(out).await.unwrap().is_empty(), "no money moved out");
    app.post(format!("{SCREEN}/{out}/refund"))
        .acting_as(&clerk)
        .json(json!({ "movement_id": 1, "refund_amount": "1" }))
        .await
        .assert_forbidden();

    app.post(SCREEN)
        .acting_as(&clerk)
        .json(form("in", "20"))
        .await
        .assert_redirect();
    let collect = newest().await;
    app.post(format!("{SCREEN}/{collect}/manual"))
        .acting_as(&clerk)
        .json(json!({ "amount": "20" }))
        .await
        .assert_redirect();
    assert_eq!(
        movements_of(collect).await.unwrap().len(),
        1,
        "money in only needs the screen permission"
    );

    let cashier = staff("cashier", &["payment.request", "payment.request.settle_out"]).await;
    app.post(format!("{SCREEN}/{out}/manual"))
        .acting_as(&cashier)
        .json(json!({ "amount": "20" }))
        .await
        .assert_redirect();
    assert_eq!(movements_of(out).await.unwrap().len(), 1);
}

#[laravel::test(app = admin_create)]
async fn without_the_screen_permission_the_screen_is_closed(app: Application) {
    assert_test_database().await;
    let outsider = staff("outsider", &[]).await;

    app.get(SCREEN).acting_as(&outsider).await.assert_forbidden();
    app.post(SCREEN)
        .acting_as(&outsider)
        .json(form("in", "1"))
        .await
        .assert_forbidden();
}

#[laravel::test(app = admin_create)]
async fn a_request_is_cancelled_only_while_it_holds_no_money_and_wrong_values_stay_on_their_fields(app: Application) {
    assert_test_database().await;
    currencies().await;
    let owner = owner().await;

    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "-5"))
        .await
        .assert_invalid(&["amount"]);
    app.post(SCREEN)
        .acting_as(&owner)
        .json(json!({ "direction": "in", "purpose": "nope", "amount": "1", "currency": "USD" }))
        .await
        .assert_invalid(&["purpose"]);

    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "50"))
        .await
        .assert_redirect();
    let paid = newest().await;
    app.post(format!("{SCREEN}/{paid}/manual"))
        .acting_as(&owner)
        .json(json!({ "amount": "10" }))
        .await
        .assert_redirect();
    app.post(format!("{SCREEN}/{paid}/cancel"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_invalid(&["cancel"]);
    app.post(format!("{SCREEN}/{paid}"))
        .acting_as(&owner)
        .json(form("in", "60"))
        .await
        .assert_invalid(&["amount"]);

    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "50"))
        .await
        .assert_redirect();
    let empty = newest().await;
    app.post(format!("{SCREEN}/{empty}/cancel"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let page = app
        .get(format!("{SCREEN}/{empty}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("request.displayStatus", "cancelled");
    app.get(format!("{SCREEN}/999999"))
        .acting_as(&owner)
        .await
        .assert_not_found();
}

#[laravel::test(app = admin_create)]
async fn the_administrator_issues_a_link_and_can_copy_it_again(app: Application) {
    assert_test_database().await;
    currencies().await;
    let owner = owner().await;
    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "75"))
        .await
        .assert_redirect();
    let id = newest().await;

    app.post(format!("{SCREEN}/{id}/link"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();

    let page = app
        .get(format!("{SCREEN}/{id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let url = page.page().props["request"]["publicUrl"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(url.contains("/pay/"), "public url: {url}");
}

#[laravel::test(app = admin_create)]
async fn the_root_administrator_narrows_the_list_to_one_store(app: Application) {
    assert_test_database().await;
    currencies().await;
    let owner = owner().await;
    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "10"))
        .await
        .assert_redirect();
    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "20"))
        .await
        .assert_redirect();
    let other = newest().await;
    db::query!("UPDATE gp247_payment_request SET store_id = 'STO-01JFAKE0000000000000000002' WHERE id = {other}")
        .update()
        .await
        .unwrap();

    let all = app.get(SCREEN).acting_as(&owner).await.assert_ok().assert_inertia();
    all.has_count("rows.data", 2).equals("showStore", true);
    let narrowed = app
        .get(format!("{SCREEN}?store=STO-01JFAKE0000000000000000002"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    narrowed.has_count("rows.data", 1).equals("rows.data.0.id", other);
}

/// The admin application with the storefront routes of the shop switched off.
fn admin_without_storefront() -> Application {
    support::payment::admin_configure()
        .with_env("GP247_SHOP_ROUTES", "false")
        .create()
}

#[laravel::test(app = admin_without_storefront)]
async fn without_the_storefront_the_detail_offers_no_payment_link(app: Application) {
    assert_test_database().await;
    currencies().await;
    let owner = owner().await;
    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "30"))
        .await
        .assert_redirect();
    let id = newest().await;

    let page = app
        .get(format!("{SCREEN}/{id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();

    page.equals("request.publicUrl", serde_json::Value::Null)
        .equals("request.linkAllowed", false);
}

/// The purpose the checkout opens by itself cannot be posted by hand, with or without the form offering it.
#[laravel::test(app = admin_create)]
async fn a_purpose_of_the_checkout_is_not_opened_by_hand(app: Application) {
    assert_test_database().await;
    currencies().await;
    let owner = owner().await;
    let before = newest().await;
    let mut posted = form("in", "10");
    posted["purpose"] = json!("order.checkout");
    app.post(SCREEN)
        .acting_as(&owner)
        .json(posted.clone())
        .await
        .assert_invalid(&["purpose"]);
    assert_eq!(newest().await, before);
    app.post(SCREEN)
        .acting_as(&owner)
        .json(form("in", "10"))
        .await
        .assert_redirect();
    app.post(format!("{SCREEN}/{}", newest().await))
        .acting_as(&owner)
        .json(posted)
        .await
        .assert_invalid(&["purpose"]);
}

/// The list keeps the requests of the chosen direction and purpose; a purpose no request has leaves it empty.
#[laravel::test(app = admin_create)]
async fn the_list_filters_by_direction_and_purpose(app: Application) {
    assert_test_database().await;
    currencies().await;
    let owner = owner().await;
    for direction in ["in", "out"] {
        app.post(SCREEN)
            .acting_as(&owner)
            .json(form(direction, "10"))
            .await
            .assert_redirect();
    }
    for (filter, count) in [
        ("direction=in", 1),
        ("direction=out", 1),
        ("purpose=test.ledger", 2),
        ("purpose=no.such.purpose", 0),
        ("direction=out&purpose=test.ledger", 1),
    ] {
        app.get(format!("{SCREEN}?{filter}"))
            .acting_as(&owner)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("rows.data", count);
    }
}
