//! Feature-Test: an ERP keeps prices and stock — each change once, whatever is sent again, and none lost to an order placed in the same
//! moment.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-product-fields
// @aidlc-story US-api-admin-write-stock-delta
// @aidlc-story US-api-admin-write-stock-absolute
// @aidlc-story US-api-admin-write-stock-batch
// @aidlc-story US-api-sync-write-idempotency
// @aidlc-story US-api-sync-write-throttle

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use api::assert_described;
use gp247_core::api_sync::application::events::EVENT_LOG;
use gp247_core::api_sync::application::idempotency::sweep;
use gp247_core::compat_foundation::application::api::switches::turn;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::admin::{admin, grant};
use support::checkout::d;
use support::erp::{Erp, done, refused};
use support::order::stock;
use support::storefront::{ROOT, configure, create, product, product_with, setting, shop_ready};

/// A shop with a mug (ten in stock) and an ERP with the account of an administrator.
async fn shop_with_a_mug(app: &Application) -> (Erp, String) {
    shop_ready().await;
    admin("amy", Some("administrator")).await;
    let mug = product_with(ROOT, "mug", "Mug", "5", "", 10).await;
    (Erp::of(app, "amy").await, mug)
}

/// Events of `kind`: what each says.
async fn events(kind: &str) -> Vec<Value> {
    let rows: Vec<String> = db::query!("SELECT data FROM gp247_api_event WHERE type = {kind} ORDER BY id")
        .select_as()
        .await
        .expect("events");
    rows.iter()
        .map(|row| serde_json::from_str(row).expect("json"))
        .collect()
}

/// The price, the cost and the status are written; a field that is not written here is named, never dropped in silence.
#[laravel::test(app = create)]
async fn prices_follow_the_erp(app: Application) {
    let (erp, mug) = shop_with_a_mug(&app).await;
    assert!(turn(EVENT_LOG.key, true).await.expect("log"));
    let path = format!("/product/{mug}");
    let told = done(
        &erp.patch(&path, json!({ "price": 7.5, "cost": "3.25", "status": 1 }))
            .await,
    );
    assert_described(&told, "Product");
    assert_eq!((&told["price"], &told["cost"]), (&json!(7.5), &json!(3.25)));
    let shown = app.get(format!("/api/v2/front/product/detail/{mug}")).await;
    assert!(shown.text().contains("7.5"), "the shop sells at it");
    let changed = events("product.updated").await;
    assert_eq!(
        (changed.len(), &changed[0]["fields"]),
        (1, &json!(["price", "cost"])),
        "{changed:?}"
    );
    done(&erp.patch(&path, json!({ "price": 7.5 })).await);
    assert_eq!(events("product.updated").await.len(), 1, "nothing differs");
    done(&erp.patch(&path, json!({ "status": 0 })).await);
    assert_eq!(
        app.get(format!("/api/v2/front/product/detail/{mug}"))
            .await
            .status()
            .as_u16(),
        404
    );

    for (wrong, field) in [
        (json!({}), "body"),
        (json!({ "price": -1 }), "price"),
        (json!({ "price": "free" }), "price"),
        (json!({ "price": 1, "sku": "X", "stock": 3 }), "sku"),
        (json!({ "status": 2 }), "status"),
    ] {
        let told = refused(&erp.patch(&path, wrong).await, 422, "validation_failed");
        assert!(told["errors"][field].is_array(), "{field}: {told}");
    }
    for name in ["price", "status"] {
        let mut blank = json!({ "price": 8, "status": 1 });
        blank[name] = Value::Null;
        let told = refused(&erp.patch(&path, blank).await, 422, "validation_failed");
        assert!(told["errors"][name].is_array(), "nothing is dropped in silence: {told}");
    }
    db::query!(
        "INSERT INTO gp247_shop_product_promotion (product_id, price_promotion, status_promotion) VALUES ({mug}, 6, 1)"
    )
    .insert()
    .await
    .expect("a promotion");
    let told = refused(
        &erp.patch(&path, json!({ "price": 6, "cost": 1 })).await,
        422,
        "validation_failed",
    );
    assert!(
        told["errors"]["price"].is_array(),
        "no dearer on promotion than without: {told}"
    );
    done(&erp.patch(&path, json!({ "price": 6.5 })).await);
    let kept: Option<String> = db::query!("SELECT trim_scale(cost)::text FROM gp247_shop_product WHERE id = {mug}")
        .scalar()
        .await
        .expect("read");
    assert_eq!(kept.as_deref(), Some("3.25"), "all of it or nothing");
    setting("product_cost", "0").await;
    let told = refused(&erp.patch(&path, json!({ "cost": 1 })).await, 422, "validation_failed");
    assert!(
        told["errors"]["cost"].is_array(),
        "the store does not keep costs: {told}"
    );
}

/// Goods come in and go out by what differs; less than nothing is refused, also where the shop sells beyond its stock.
#[laravel::test(app = create)]
async fn stock_moves_by_the_difference(app: Application) {
    let (erp, mug) = shop_with_a_mug(&app).await;
    assert!(turn(EVENT_LOG.key, true).await.expect("log"));
    setting("product_buy_out_of_stock", "1").await;
    let path = format!("/product/{mug}/stock");
    let told = done(
        &erp.send("POST", &path, Some("receipt-0001"), json!({ "delta": 5 }))
            .await,
    );
    assert_described(&told, "AdminProductStockResult");
    assert_eq!((&told["id"], &told["stock"]), (&json!(mug), &json!(15)));
    assert_eq!(stock(&mug).await, (d("15"), d("0")), "no sale");
    let moved = events("stock.changed").await;
    assert_eq!(
        (&moved[0]["delta"], &moved[0]["stock"]),
        (&json!(5), &json!(15)),
        "{moved:?}"
    );
    done(
        &erp.send("POST", &path, Some("issue-00001"), json!({ "delta": -15 }))
            .await,
    );
    refused(
        &erp.send("POST", &path, Some("issue-00002"), json!({ "delta": -1 }))
            .await,
        422,
        "stock_would_be_negative",
    );
    assert_eq!(stock(&mug).await.0, d("0"));

    refused(
        &erp.post(&path, json!({ "delta": 1 })).await,
        400,
        "idempotency_key_required",
    );
    refused(
        &erp.send("PATCH", &format!("/product/{mug}"), Some(""), json!({ "status": 1 }))
            .await,
        400,
        "idempotency_key_required",
    );
    refused(
        &erp.send("POST", &path, Some("short"), json!({ "delta": 1 })).await,
        400,
        "idempotency_key_required",
    );
    for (turn, wrong) in [
        json!({}),
        json!({ "delta": 0 }),
        json!({ "delta": 1, "set": 2 }),
        json!({ "delta": 0.5 }),
        json!({ "set": -1 }),
        json!({ "delta": 1e12 }),
    ]
    .into_iter()
    .enumerate()
    {
        refused(
            &erp.send("POST", &path, Some(&format!("wrong-{turn:05}")), wrong).await,
            422,
            "validation_failed",
        );
    }
    setting("product_qty_decimal", "1").await;
    done(
        &erp.send("POST", &path, Some("half-000001"), json!({ "delta": 0.5 }))
            .await,
    );
    assert_eq!(stock(&mug).await.0, d("0.5"));
    db::query!("UPDATE gp247_shop_product SET kind = 1 WHERE id = {mug}")
        .update()
        .await
        .expect("a set");
    refused(
        &erp.send("POST", &path, Some("build-00001"), json!({ "delta": 1 }))
            .await,
        422,
        "stock_managed_by_components",
    );
    db::query!("UPDATE gp247_shop_product SET kind = 2 WHERE id = {mug}")
        .update()
        .await
        .expect("a group");
    refused(
        &erp.send("POST", &path, Some("group-00001"), json!({ "set": 1 })).await,
        422,
        "group_has_no_stock",
    );
    let told = refused(
        &erp.patch(&format!("/product/{mug}"), json!({ "price": 9 })).await,
        422,
        "validation_failed",
    );
    assert!(told["errors"]["price"].is_array(), "{told}");
}

/// Only an administrator overwrites the stock, whatever else a role may do with products.
#[laravel::test(app = create)]
async fn only_an_administrator_sets_the_stock(app: Application) {
    let (erp, mug) = shop_with_a_mug(&app).await;
    let clerk = admin("clerk", None).await;
    grant(&clerk, "ANY::gp247_admin/product*").await;
    let tool = Erp::of(&app, "clerk").await;
    let path = format!("/product/{mug}/stock");
    done(
        &tool
            .send("POST", &path, Some("receipt-0001"), json!({ "delta": 1 }))
            .await,
    );
    refused(
        &tool.send("POST", &path, Some("count-00001"), json!({ "set": 3 })).await,
        403,
        "forbidden",
    );
    let told = done(&erp.send("POST", &path, Some("count-00001"), json!({ "set": 3 })).await);
    assert_eq!(told["stock"], 3);
    let batch = done(
        &tool
            .send(
                "POST",
                "/stock/batch",
                Some("batch-00001"),
                json!({ "items": [{ "id": mug, "set": 9 }] }),
            )
            .await,
    );
    assert_eq!(batch["results"][0]["code"], "forbidden");
    assert_eq!(stock(&mug).await.0, d("3"));
}

/// What is sent again under its key is told again and not done again — to this account only, and only for the same request.
#[laravel::test(app = create)]
async fn a_key_moves_the_stock_once(app: Application) {
    let (erp, mug) = shop_with_a_mug(&app).await;
    admin("bob", Some("administrator")).await;
    let path = format!("/product/{mug}/stock");
    let first = erp
        .send("POST", &path, Some("receipt-0001"), json!({ "delta": 5 }))
        .await;
    assert!(first.header("idempotent-replayed").is_none());
    done(&first);
    done(
        &erp.send("POST", &path, Some("receipt-0002"), json!({ "delta": 1 }))
            .await,
    );
    let again = erp
        .send("POST", &path, Some("receipt-0001"), json!({ "delta": 5 }))
        .await;
    assert_eq!(
        (again.text(), again.header("idempotent-replayed")),
        (first.text(), Some("true"))
    );
    assert_eq!(stock(&mug).await.0, d("16"));
    refused(
        &erp.send("POST", &path, Some("receipt-0001"), json!({ "delta": 6 }))
            .await,
        409,
        "idempotency_key_reused",
    );
    let bob = Erp::of(&app, "bob").await;
    done(
        &bob.send("POST", &path, Some("receipt-0001"), json!({ "delta": 1 }))
            .await,
    );
    assert_eq!(stock(&mug).await.0, d("17"));

    // A refusal is an answer too: later stock does not turn it into a change nobody asks for any more.
    refused(
        &erp.send("POST", &path, Some("issue-00001"), json!({ "delta": -20 }))
            .await,
        422,
        "stock_would_be_negative",
    );
    done(
        &erp.send("POST", &path, Some("receipt-0003"), json!({ "delta": 20 }))
            .await,
    );
    refused(
        &erp.send("POST", &path, Some("issue-00001"), json!({ "delta": -20 }))
            .await,
        422,
        "stock_would_be_negative",
    );
    app.travel(25.hours());
    let erp = Erp::of(&app, "amy").await;
    assert_eq!(sweep().await.expect("sweep"), 5);
    done(
        &erp.send("POST", &path, Some("receipt-0001"), json!({ "delta": 5 }))
            .await,
    );
    assert_eq!(stock(&mug).await.0, d("42"));
}

/// Each line of a list has its own result, told in the order sent; a mistake in the list itself carries out nothing.
#[laravel::test(app = create)]
async fn a_list_is_carried_out_line_by_line(app: Application) {
    let (erp, mug) = shop_with_a_mug(&app).await;
    let (cup, hat) = (
        product_with(ROOT, "cup", "Cup", "3", "", 4).await,
        product(ROOT, "hat", "Hat", "9").await,
    );
    db::query!("UPDATE gp247_shop_product SET sku = 'CUP' WHERE id = {cup}")
        .update()
        .await
        .expect("sku");
    db::query!("UPDATE gp247_shop_product SET sku = 'TWIN' WHERE id IN ({hat}, {mug})")
        .update()
        .await
        .expect("sku");
    let items = json!([
        { "id": mug, "delta": 2 }, { "sku": "CUP", "delta": -9 }, { "sku": "TWIN", "delta": 1 }, { "sku": "NONE", "delta": 1 },
        { "id": "PRD-none", "delta": 1 }, { "sku": "CUP", "set": 7 }, { "id": mug, "delta": -1 }, { "id": mug, "delta": 0.5 },
    ]);
    let told = done(
        &erp.send("POST", "/stock/batch", Some("batch-00001"), json!({ "items": items }))
            .await,
    );
    assert_described(&told, "AdminStockBatchResult");
    let results: Vec<Value> = told["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|line| {
            if line["ok"] == true {
                line["stock"].clone()
            } else {
                line["code"].clone()
            }
        })
        .collect();
    let expected = [
        json!(12),
        json!("stock_would_be_negative"),
        json!("sku_ambiguous"),
        json!("sku_not_found"),
        json!("not_found"),
        json!(7),
        json!(11),
        json!("invalid_quantity"),
    ];
    assert_eq!(results, expected);
    assert_eq!(
        (&told["ok"], &told["failed"], &told["results"][5]["id"]),
        (&json!(3), &json!(5), &json!(cup))
    );
    assert_eq!((stock(&mug).await.0, stock(&cup).await.0), (d("11"), d("7")));

    let long: Vec<Value> = (0..101).map(|_| json!({ "id": mug, "delta": 1 })).collect();
    for (turn, (wrong, field)) in [
        (json!({}), "items"),
        (json!({ "items": [] }), "items"),
        (json!({ "items": long }), "items"),
        (
            json!({ "items": [{ "id": mug, "delta": 1 }, { "delta": 1 }] }),
            "items.1.id",
        ),
        (
            json!({ "items": [{ "id": mug, "delta": 1 }, { "sku": "CUP", "delta": "x" }] }),
            "items.1.delta",
        ),
        (
            json!({ "items": [{ "id": mug, "delta": 1, "note": "x" }, 5] }),
            "items.0.note",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let told = refused(
            &erp.send("POST", "/stock/batch", Some(&format!("wrong-{turn:05}")), wrong)
                .await,
            422,
            "validation_failed",
        );
        assert!(told["errors"][field].is_array(), "{field}: {told}");
    }
    assert_eq!(stock(&mug).await.0, d("11"), "nothing of a list with a mistake");
}

/// Writes have a limit of their own for each account; reading does not count.
#[laravel::test(app = with_a_small_limit)]
async fn one_account_cannot_flood_the_site_with_writes(app: Application) {
    app.freeze_time();
    let (erp, mug) = shop_with_a_mug(&app).await;
    admin("bob", Some("administrator")).await;
    let path = format!("/product/{mug}");
    for price in [1, 2] {
        done(&erp.patch(&path, json!({ "price": price })).await);
    }
    let answer = erp.patch(&path, json!({ "price": 3 })).await;
    refused(&answer, 429, "too_many_attempts");
    assert!(answer.header("retry-after").is_some());
    app.get(format!("/api/v2/core/product/detail/{mug}"))
        .token(&erp.token)
        .await
        .assert_ok();
    done(&Erp::of(&app, "bob").await.patch(&path, json!({ "price": 3 })).await);
}

fn with_a_small_limit() -> Application {
    configure().with_env("GP247_API_WRITE_THROTTLE", "2").create()
}
