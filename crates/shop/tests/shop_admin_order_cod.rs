//! Feature-Test: cash on delivery a carrier settled reaches the order ledger through a queued job — once per
//! `<carrier>:<tracking>` reference, at most what the order still owes (the rest is a warning in its history) — and an unknown order or a bad amount is dropped without failing.
// @aidlc-unit shop-admin
// @aidlc-story US-shop-shipping-cod
// @aidlc-story US-SADM-order-payment-ledger
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam

mod support;

use gp247_core::admin_shell::application::notices::Notice;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::domain::order::status::PROCESSING;
use gp247_shop::shop_admin::infrastructure::listeners::cod::{RecordCodSettlement, record_settlement};
use gp247_shop::shop_shipping::application::events::ShipmentCodSettled;
use laravel::db;
use laravel::event;
use laravel::numeric::Decimal;
use support::order::{ROOT, history, order, product};

fn settlement(order: &str, amount: &str) -> RecordCodSettlement {
    RecordCodSettlement {
        order_id: order.into(),
        amount: amount.into(),
        method: "CoreShip".into(),
        txn_id: format!("CoreShip:TRK-{order}"),
        note: "COD".into(),
    }
}

async fn ledger(id: &str) -> Vec<(String, Decimal)> {
    db::query!(
        "SELECT COALESCE(gateway_transaction_id, ''), amount FROM gp247_shop_order_transaction WHERE order_id = {id}"
    )
    .select_as()
    .await
    .unwrap()
}

#[laravel::test(app = support::create)]
async fn a_cod_settlement_is_written_once_and_bad_ones_are_dropped() {
    assert_test_database().await;
    let shirt = product(ROOT, "COD", "5").await;
    let id = order(ROOT, "OD-COD", PROCESSING, &[(&shirt, "1", "100")]).await;

    record_settlement(&settlement(&id, "100")).await.unwrap();
    record_settlement(&settlement(&id, "100")).await.unwrap();
    record_settlement(&settlement("OD-GONE", "100")).await.unwrap();
    record_settlement(&settlement(&id, "abc")).await.unwrap();

    assert_eq!(
        ledger(&id).await,
        vec![(format!("CoreShip:TRK-{id}"), "100".parse().unwrap())]
    );
}

#[laravel::test(app = support::create)]
async fn the_shipping_event_queues_the_ledger_line() {
    assert_test_database().await;
    let shirt = product(ROOT, "COD2", "5").await;
    let id = order(ROOT, "OD-COD2", PROCESSING, &[(&shirt, "1", "100")]).await;

    ShipmentCodSettled {
        order_id: id.clone(),
        amount: "60".into(),
        currency: "USD".into(),
        method: "CoreShip".into(),
        txn_id: "CoreShip:T2".into(),
        note: "COD".into(),
    }
    .dispatch()
    .await
    .unwrap();

    assert_eq!(
        ledger(&id).await,
        vec![("CoreShip:T2".to_string(), "60".parse().unwrap())]
    );
}

#[laravel::test(app = support::create)]
async fn cod_of_an_order_paid_meanwhile_is_not_recorded_twice_but_noted_once() {
    assert_test_database().await;
    let shirt = product(ROOT, "COD3", "5").await;
    let events = event::fake();
    for (id, received, recorded) in [("OD-COD-PART", "30", Some("70")), ("OD-COD-PAID", "100", None)] {
        order(ROOT, id, PROCESSING, &[(&shirt, "1", "100")]).await;
        let paid: Decimal = received.parse().unwrap();
        db::query!("UPDATE gp247_shop_order SET received = {paid}, balance = total - {paid} WHERE id = {id}")
            .update()
            .await
            .unwrap();

        record_settlement(&settlement(id, "100")).await.unwrap();
        if recorded.is_some() {
            record_settlement(&settlement(id, "100")).await.unwrap();
        }

        let amounts: Vec<Decimal> = ledger(id).await.into_iter().map(|line| line.1).collect();
        assert_eq!(
            amounts,
            recorded
                .map(|a| a.parse().unwrap())
                .into_iter()
                .collect::<Vec<Decimal>>(),
            "{id}"
        );
        events.assert_dispatched_where::<Notice>(|notice| notice.id == id);
        let excess = if recorded.is_some() { "30" } else { "100" };
        let notes = history(id)
            .await
            .iter()
            .filter(|l| l.contains("above what the order owed"))
            .count();
        assert_eq!(notes, 1, "{id}");
        assert!(
            history(id)
                .await
                .iter()
                .any(|l| l.starts_with(&format!("COD of CoreShip: {excess} USD"))),
            "{id}"
        );
    }
}
