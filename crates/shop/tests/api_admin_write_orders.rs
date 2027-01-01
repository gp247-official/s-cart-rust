//! Feature-Test: an ERP says where orders stand, how they are sent and what was noted, with the consequences the order screen has — and
//! locks customers.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-order-status
// @aidlc-story US-api-admin-write-order-shipping
// @aidlc-story US-api-admin-write-order-note
// @aidlc-story US-api-admin-write-customer-status

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use api::assert_described;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::kernel::StoreId;
use gp247_shop::api_admin_write::infrastructure::fields::Writer;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{admin, grant};
use support::buyer::Buyer;
use support::checkout::{checkout_ready, d};
use support::customer::{create, customer, customers_ready};
use support::erp::{Erp, done, refused};
use support::order::{history, order, product, set_config, statuses, stock};
use support::storefront::{ROOT, VENDOR, vendor_store};

/// A shop with an order of two mugs, and an ERP with the account of an administrator.
async fn shop_with_an_order(app: &Application) -> Erp {
    customers_ready().await;
    statuses().await;
    admin("amy", Some("administrator")).await;
    product(ROOT, "MUG", "5").await;
    order(ROOT, "O-1", 1, &[("PRD-MUG", "2", "5")]).await;
    Erp::of(app, "amy").await
}

/// Id of the product with `sku`.
async fn id_of(sku: &str) -> String {
    db::query!("SELECT id FROM gp247_shop_product WHERE sku = {sku}")
        .scalar()
        .await
        .expect("read")
        .expect("the product")
}

/// Canceling gives the goods back, taking the order up again takes them; the history says who and how. Saying what is so already
/// writes nothing.
#[laravel::test(app = create)]
async fn a_status_has_the_consequences_of_the_screen(app: Application) {
    let erp = shop_with_an_order(&app).await;
    let mug = id_of("MUG").await;
    let (full, _) = stock(&mug).await;
    let told = done(&erp.post("/order/O-1/status", json!({ "status": 4 })).await);
    assert_described(&told, "Order");
    assert_eq!((&told["id"], &told["status"]), (&json!("O-1"), &json!(4)));
    assert_eq!(stock(&mug).await.0, full.clone() + d("2"));
    let lines = history("O-1").await;
    assert!(
        lines
            .last()
            .is_some_and(|line| line.contains("from '1' to '4'") && line.ends_with("(API)")),
        "{lines:?}"
    );
    done(&erp.post("/order/O-1/status", json!({ "status": "4" })).await);
    assert_eq!(history("O-1").await.len(), lines.len(), "nothing new");
    done(&erp.post("/order/O-1/status", json!({ "status": 1 })).await);
    assert_eq!(stock(&mug).await.0, full);

    done(&erp.post("/order/O-1/status", json!({ "status": 4 })).await);
    set_config(ROOT, "product_stock", "1").await;
    set_config(ROOT, "product_buy_out_of_stock", "0").await;
    db::query!("UPDATE gp247_shop_product SET stock = 1")
        .update()
        .await
        .expect("sold elsewhere");
    refused(
        &erp.post("/order/O-1/status", json!({ "status": 1 })).await,
        409,
        "admin.order.reopen_blocked_stock",
    );
    for wrong in [
        json!({}),
        json!({ "status": 999 }),
        json!({ "status": "paid" }),
        json!({ "status": 2, "note": "x" }),
    ] {
        refused(&erp.post("/order/O-1/status", wrong).await, 422, "validation_failed");
    }
    refused(
        &erp.post("/order/O-9/status", json!({ "status": 2 })).await,
        404,
        "not_found",
    );
}

/// The tracking number is kept where the screen keeps it; the payment status is never written, and a refused number leaves the status
/// as it was.
#[laravel::test(app = create)]
async fn a_warehouse_tells_how_an_order_is_sent(app: Application) {
    let erp = shop_with_an_order(&app).await;
    order(ROOT, "O-2", 1, &[]).await;
    let sent =
        json!({ "shipping_status": 2, "tracking_number": "VN123", "tracking_url": "https://post.example/VN123" });
    let told = done(&erp.post("/order/O-1/shipping", sent).await);
    assert_described(&told, "Order");
    assert_eq!(told["shipping_status"], 2);
    let kept: Vec<(String, String, String)> = db::query!(
        "SELECT order_id, tracking_number, tracking_url FROM gp247_shop_shipment WHERE plugin_key = 'manual'"
    )
    .select_as()
    .await
    .expect("shipments");
    assert_eq!(
        kept,
        [("O-1".into(), "VN123".into(), "https://post.example/VN123".into())]
    );

    // The same number again is nothing new, and does not take the address away.
    let lines = history("O-1").await;
    assert!(lines.iter().any(|line| line == "Tracking: VN123 (API)"), "{lines:?}");
    done(
        &erp.post("/order/O-1/shipping", json!({ "tracking_number": "VN123" }))
            .await,
    );
    let address: Option<String> = db::query!("SELECT tracking_url FROM gp247_shop_shipment WHERE order_id = 'O-1'")
        .scalar()
        .await
        .expect("read");
    assert_eq!(address.as_deref(), Some("https://post.example/VN123"));
    assert_eq!(history("O-1").await, lines);
    refused(
        &erp.post(
            "/order/O-2/shipping",
            json!({ "shipping_status": 2, "tracking_number": "VN123" }),
        )
        .await,
        409,
        "tracking_taken",
    );
    let status: Option<i32> = db::query!("SELECT shipping_status FROM gp247_shop_order WHERE id = 'O-2'")
        .scalar()
        .await
        .expect("read");
    assert_eq!(status, Some(1), "all of it or nothing");
    for (wrong, field) in [
        (json!({}), "shipping_status"),
        (json!({ "payment_status": 3, "shipping_status": 2 }), "payment_status"),
        (json!({ "shipping_status": 99 }), "shipping_status"),
        (json!({ "tracking_url": "https://post.example" }), "tracking_number"),
        (
            json!({ "tracking_number": "1", "tracking_url": "javascript:alert(1)" }),
            "tracking_url",
        ),
        (json!({ "tracking_number": "x".repeat(101) }), "tracking_number"),
        (json!({ "tracking_number": ["1"] }), "tracking_number"),
    ] {
        let told = refused(&erp.post("/order/O-1/shipping", wrong).await, 422, "validation_failed");
        assert!(told["errors"][field].is_array(), "{field}: {told}");
    }
    done(&erp.post("/order/O-1/status", json!({ "status": 4 })).await);
    refused(
        &erp.post("/order/O-1/shipping", json!({ "tracking_number": "VN9" }))
            .await,
        409,
        "admin.shipment.order_locked",
    );
}

/// A note is a line of the history, shown as it was typed; the comment of the shopper stays.
#[laravel::test(app = create)]
async fn a_note_goes_into_the_history(app: Application) {
    let erp = shop_with_an_order(&app).await;
    done(
        &erp.post(
            "/order/O-1/notes",
            json!({ "content": "Called <script>x</script>\nno answer" }),
        )
        .await,
    );
    let line = history("O-1").await.pop().expect("a line");
    assert_eq!(line, "[API] Called &lt;script&gt;x&lt;/script&gt;<br>\nno answer");
    for wrong in [
        json!({}),
        json!({ "content": "  " }),
        json!({ "content": "x".repeat(1001) }),
        json!({ "content": 5 }),
    ] {
        refused(&erp.post("/order/O-1/notes", wrong).await, 422, "validation_failed");
    }
}

/// An account writes what it may change on the screens, in its own store, and nothing else.
#[laravel::test(app = create)]
async fn an_account_writes_what_its_role_lets_it(app: Application) {
    shop_with_an_order(&app).await;
    let clerk = admin("clerk", None).await;
    grant(&clerk, "GET::gp247_admin/order").await;
    let erp = Erp::of(&app, "clerk").await;
    refused(
        &erp.post("/order/O-1/status", json!({ "status": 2 })).await,
        403,
        "forbidden",
    );
    let keeper = admin("keeper", None).await;
    grant(&keeper, "ANY::gp247_admin/order*").await;
    let erp = Erp::of(&app, "keeper").await;
    done(&erp.post("/order/O-1/status", json!({ "status": 2 })).await);
    refused(
        &erp.patch("/customer/CUS-1", json!({ "status": 0 })).await,
        403,
        "forbidden",
    );
    refused(
        &erp.patch("/product/PRD-MUG", json!({ "price": 1 })).await,
        403,
        "forbidden",
    );
    let stranger = Erp {
        token: "gp247_at_nobody".into(),
        ..erp
    };
    refused(
        &stranger.post("/order/O-1/status", json!({ "status": 2 })).await,
        401,
        "unauthenticated",
    );
}

/// A locked customer is out of every application at once; nothing else about them can be written.
#[laravel::test(app = create)]
async fn a_customer_is_locked_at_once(app: Application) {
    checkout_ready().await;
    let ana = customer("ana@example.com").await;
    admin("amy", Some("administrator")).await;
    let erp = Erp::of(&app, "amy").await;
    let mut phone = Buyer::of(&app, "ana@example.com").await;
    phone.get("/member/profile").await;
    let path = format!("/customer/{ana}");
    let told = done(&erp.patch(&path, json!({ "status": 0 })).await);
    assert_described(&told, "Customer");
    assert_eq!(told["status"], 0);
    assert_eq!(
        phone.send("GET", "/member/profile", None, &[]).await.status().as_u16(),
        401
    );
    done(&erp.patch(&path, json!({ "status": 1 })).await);
    for wrong in [
        json!({}),
        json!({ "status": 2 }),
        json!({ "status": 0, "email": "x@example.com" }),
    ] {
        refused(&erp.patch(&path, wrong).await, 422, "validation_failed");
    }
    let kept: Option<String> = db::query!("SELECT email FROM gp247_shop_customer WHERE id = {ana}")
        .scalar()
        .await
        .expect("read");
    assert_eq!(kept.as_deref(), Some("ana@example.com"));
}

/// With stores of their own, what another store has is not there.
#[laravel::test(app = create)]
async fn a_record_that_is_not_there_is_not_found(app: Application) {
    let erp = shop_with_an_order(&app).await;
    vendor_store().await;
    order(VENDOR, "O-V", 1, &[]).await;
    // An administrator of the root store works on every store: the change is made in the store of the order.
    done(&erp.post("/order/O-V/status", json!({ "status": 2 })).await);
    for path in ["/order/O-0/notes", "/order/%00/notes"] {
        let answer = erp.post(path, json!({ "content": "x" })).await;
        assert_eq!(answer.status().as_u16(), 404, "{}", answer.text());
    }
    // One who works on a store of their own has no order of another.
    let vendor = Writer {
        user: admin("vendor", None).await,
        scope: AdminStore::of_many(StoreId::parse(VENDOR).expect("a store")),
    };
    assert!(vendor.on("gp247_shop_order", "O-V").await.is_ok());
    let error = vendor.on("gp247_shop_order", "O-1").await.expect_err("another store's");
    assert_eq!(error.status().as_u16(), 404);
}
