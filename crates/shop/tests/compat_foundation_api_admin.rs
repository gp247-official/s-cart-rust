//! Feature-Test: what administrators read of the shop through REST API v2 — the records of their screens, kept to what
//! their role opens.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-story US-CMP-api-public-field-allowlist
// @aidlc-story US-CMP-api-include-relations
// @aidlc-story US-CMP-api-admin-store-scope
// @aidlc-adr ADR-compat-foundation-api-resource-contract

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use api::{assert_described, assert_refused, body, core, open_admin_api, token};
use gp247_core::compat_foundation::application::api::query::ApiQuery;
use gp247_core::compat_foundation::application::api::reading::{Reader, Record, page};
use gp247_core::compat_foundation::application::api::resource::View;
use gp247_core::kernel::{Locale, StoreId};
use gp247_shop::compat_foundation::application::api::products;
use gp247_shop::compat_foundation::application::api::resources::PRODUCT;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::storefront::{
    ROOT, VENDOR, brand, category, create, in_category, index_ready, product, promotion, setting, shop_ready,
};

/// The shop with its administrators' API open, and the token of an administrator called `amy`.
async fn ready(app: &Application) -> String {
    shop_ready().await;
    support::admin::admin("amy", Some("administrator")).await;
    open_admin_api().await;
    token(app, "amy").await
}

/// The answer to `path` for the bearer of `token`, which must be there.
async fn read(app: &Application, token: &str, path: &str) -> Value {
    let answer = app.get(core(path)).token(token).await;
    answer.assert_ok();
    body(&answer)
}

/// Ids of a list.
fn ids(list: &Value) -> Vec<&str> {
    list["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|row| row["id"].as_str().expect("id"))
        .collect()
}

/// An administrator is told of every product, whatever its status, with what only the staff may know.
#[laravel::test(app = create)]
async fn an_administrator_reads_every_product_and_all_of_it(app: Application) {
    let amy = ready(&app).await;
    let shirt = product(ROOT, "shirt", "Shirt", "20").await;
    let draft = product(ROOT, "draft", "Draft", "5").await;
    promotion(&shirt, "15").await;
    let hidden = category(ROOT, "hidden", "Hidden", "0").await;
    in_category(&shirt, &hidden).await;
    db::query!("UPDATE gp247_shop_category SET status = 0")
        .update()
        .await
        .expect("category");
    db::query!("UPDATE gp247_shop_product SET status = 0, approve = 0 WHERE id = {draft}")
        .update()
        .await
        .expect("draft");
    db::query!("UPDATE gp247_shop_product SET cost = 7.5, supplier_id = 'SUP-1' WHERE id = {shirt}")
        .update()
        .await
        .expect("cost");
    db::query!("UPDATE gp247_shop_product_description SET content = '<p onclick=\"x\">As written</p>'")
        .update()
        .await
        .expect("content");
    setting("product_price", "0").await;

    let told = read(&app, &amy, "/product/detail/PRD-shirt?include=categories").await["data"].clone();
    assert_described(&told, "Product");
    assert_eq!(
        (&told["cost"], &told["stock"], &told["supplier_id"]),
        (&json!(7.5), &json!(10), &json!("SUP-1"))
    );
    assert_eq!(
        (&told["price"], &told["price_final"]),
        (&json!(20), &json!(15)),
        "the staff always sees prices"
    );
    assert_eq!(told["categories"][0]["name"], "Hidden");
    assert_eq!(told["content"], "<p onclick=\"x\">As written</p>");
    assert_eq!(
        ids(&read(&app, &amy, "/product/list?filter[status]=0").await),
        [draft.as_str()]
    );
    assert_eq!(read(&app, &amy, "/product/list").await["meta"]["total"], 2);
    index_ready().await;
    assert_eq!(ids(&read(&app, &amy, "/product/list?q=draft").await), [draft.as_str()]);
    let sync = app
        .get(core("/product/list?updated_since=2026-01-01"))
        .token(&amy)
        .await;
    assert_refused(&sync, 422, "validation_failed");
}

/// An order comes with its lines and totals, and with its money and history for those who ask.
#[laravel::test(app = create)]
async fn an_order_is_told_whole(app: Application) {
    let amy = ready(&app).await;
    let shirt = product(ROOT, "shirt", "Shirt", "20").await;
    let order = support::order::order(ROOT, "O-1", 1, &[(&shirt, "2", "19.5"), (&shirt, "1", "5")]).await;
    support::order::order(ROOT, "O-2", 3, &[]).await;
    db::query!(
        "UPDATE gp247_shop_order SET email = 'ann@example.com', phone = '0900', ip = '10.0.0.9' WHERE id = {order}"
    )
    .update()
    .await
    .expect("order");
    db::query!("INSERT INTO gp247_shop_order_total (id, order_id, title, code, value, text, sort) VALUES ('T-2', {order}, 'Total', 'total', 44, '$44', 100), ('T-1', {order}, 'Sub total', 'subtotal', 44, '$44', 1)").insert().await.expect("totals");
    db::query!("INSERT INTO gp247_shop_order_history (id, order_id, content, admin_id, customer_id, order_status_id, add_date) VALUES ('H-1', {order}, 'Change <b>phone</b> to ''&lt;1&gt;''', '0', '0', 1, '2026-12-01 10:00:00')").insert().await.expect("history");
    db::query!("INSERT INTO gp247_shop_order_transaction (id, order_id, type, amount, amount_base, currency, paid_at, created_at, deleted_at) VALUES ('M-1', {order}, 'payment', 44, 44, 'USD', '2026-12-01 10:00:00', '2026-12-01 10:00:00', NULL), ('M-2', {order}, 'payment', 1, 1, 'USD', NULL, NULL, '2026-12-02 10:00:00')").insert().await.expect("money");

    let plain = read(&app, &amy, "/order/detail/O-1").await["data"].clone();
    assert_eq!(
        (&plain["total"], &plain["status"], &plain["ip"]),
        (&json!(44), &json!(1), &json!("10.0.0.9"))
    );
    assert_described(&plain, "Order");
    assert_eq!(plain["details"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        (&plain["details"][0]["qty"], &plain["details"][0]["price"]),
        (&json!(2), &json!(19.5))
    );
    assert!(plain["details"][0].get("order_id").is_none() && plain["details"][0].get("currency").is_none());
    assert_eq!(
        plain["totals"],
        json!([
            { "code": "subtotal", "title": "Sub total", "value": 44, "text": "$44" },
            { "code": "total", "title": "Total", "value": 44, "text": "$44" }
        ])
    );
    assert!(plain.get("transactions").is_none() && plain.get("checkout_token").is_none());

    let more = read(&app, &amy, "/order/list?q=ann@&include=transactions,histories&fields[transaction]=amount,paid_at&fields[order]=total,transactions,histories").await;
    assert_eq!(ids(&more), ["O-1"]);
    assert_eq!(
        more["data"][0]["transactions"],
        json!([{ "id": "M-1", "amount": 44, "paid_at": "2026-12-01T10:00:00+00:00" }]),
        "one that was deleted is not told"
    );
    let line = &more["data"][0]["histories"][0];
    assert_described(line, "OrderHistory");
    assert_described(&more["data"][0]["transactions"][0], "OrderTransaction");
    assert_eq!(
        (&line["content"], &line["created_at"]),
        (&json!("Change phone to '<1>'"), &json!("2026-12-01T10:00:00+00:00"))
    );
    assert_eq!(ids(&read(&app, &amy, "/order/list?filter[status]=3").await), ["O-2"]);
    assert_eq!(ids(&read(&app, &amy, "/order/list?q=O-2").await), ["O-2"]);
}

/// Customers are told without a trace of their password or of the way they are remembered.
#[laravel::test(app = create)]
async fn a_customer_is_told_without_secrets(app: Application) {
    let amy = ready(&app).await;
    let bob = support::customer::customer("bob@example.com").await;
    let told = read(&app, &amy, &format!("/customer/detail/{bob}")).await["data"].clone();
    assert_described(&told, "Customer");
    assert_eq!(
        (&told["email"], &told["status"]),
        (&json!("bob@example.com"), &json!(1))
    );
    let text = told.to_string();
    for secret in ["password", "remember", "address_meta", "$argon", "$2"] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    assert_eq!(
        ids(&read(&app, &amy, "/customer/list?q=BOB&sort=-created_at").await),
        [bob.as_str()]
    );
    assert!(ids(&read(&app, &amy, "/customer/list?filter[status]=0").await).is_empty());
}

/// Brands, suppliers and categories follow their screens.
#[laravel::test(app = create)]
async fn the_other_screens_are_read_the_same_way(app: Application) {
    let amy = ready(&app).await;
    let acme = brand(ROOT, "acme", "Acme").await;
    let tops = category(ROOT, "tops", "Tops", "0").await;
    db::query!("INSERT INTO gp247_shop_supplier (id, name, alias, email, status, store_id, sort) VALUES ('SUP-1', 'Mill', 'mill', 'sales@mill.example', 0, '1', 0)").insert().await.expect("supplier");
    db::query!("UPDATE gp247_shop_brand SET status = 0")
        .update()
        .await
        .expect("brand");
    assert_eq!(
        ids(&read(&app, &amy, "/brand/list?filter[status]=0").await),
        [acme.as_str()]
    );
    assert_eq!(read(&app, &amy, "/brand/detail/BRA-acme").await["data"]["status"], 0);
    assert_eq!(
        ids(&read(&app, &amy, "/category/list?q=tops&filter[status]=1").await),
        [tops.as_str()]
    );
    assert_eq!(ids(&read(&app, &amy, "/supplier/list?q=sales@mill").await), ["SUP-1"]);
    let mill = read(&app, &amy, "/supplier/detail/SUP-1").await["data"].clone();
    assert_eq!(mill["email"], "sales@mill.example");
    assert_described(&mill, "Supplier");
}

/// Without a token nothing is read; without the screen neither is its data.
#[laravel::test(app = create)]
async fn data_is_read_only_by_those_who_open_its_screen(app: Application) {
    ready(&app).await;
    support::admin::admin("ben", None).await;
    let ben = token(&app, "ben").await;
    for name in ["product", "category", "brand", "supplier", "customer", "order"] {
        for path in [format!("/{name}/list"), format!("/{name}/detail/x")] {
            assert_refused(&app.get(core(&path)).await, 401, "unauthenticated");
            assert_refused(&app.get(core(&path)).token(&ben).await, 403, "forbidden");
        }
    }
}

/// The right to one screen opens the data of that screen and of no other.
#[laravel::test(app = create)]
async fn the_right_to_one_screen_opens_no_other(app: Application) {
    ready(&app).await;
    for name in ["product", "category", "brand", "supplier", "customer", "order"] {
        let clerk = support::admin::admin(&format!("clerk-{name}"), None).await;
        support::admin::grant(&clerk, &format!("GET::gp247_admin/{name}")).await;
        let clerk = token(&app, &format!("clerk-{name}")).await;
        for asked in ["product", "category", "brand", "supplier", "customer", "order"] {
            let answer = app.get(core(&format!("/{asked}/list"))).token(&clerk).await;
            let expected = if asked == name { 200 } else { 403 };
            assert_eq!(answer.status().as_u16(), expected, "{name} asks for {asked}");
        }
    }
}

/// An administrator kept to one store reads the records of that store only.
#[laravel::test(app = create)]
async fn an_administrator_of_one_store_reads_only_its_records(_app: Application) {
    shop_ready().await;
    support::storefront::vendor_store().await;
    product(ROOT, "ours", "Ours", "1").await;
    let theirs = product(VENDOR, "theirs", "Theirs", "1").await;
    let view = View {
        admin: true,
        detail: false,
    };
    let reader = |only_store| Reader {
        store: StoreId::root(),
        only_store,
        customer: None,
        site_locale: Locale::fallback(),
        locale: Locale::fallback(),
        view,
        query: ApiQuery::parse(&[], &PRODUCT, view, 3).expect("nothing asked"),
    };
    let vendor = reader(Some(StoreId::parse(VENDOR).expect("store")));
    let rows = products::rows(&vendor).await.expect("rows");
    let page = page(&vendor, &PRODUCT, rows.into()).await.expect("page");
    assert_eq!(
        page.records.iter().map(Record::id).collect::<Vec<_>>(),
        [theirs.as_str()]
    );
    let every = reader(None);
    assert_eq!(
        products::rows(&every)
            .await
            .expect("rows")
            .count()
            .await
            .expect("count"),
        2
    );
}
