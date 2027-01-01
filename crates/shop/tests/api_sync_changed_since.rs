//! Feature-Test: an outside system reads what changed since it last asked, page after page, without missing or repeating a
//! record — and a sale, a payment or a change of currency counts as a change.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-changed-since-filter

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use api::{assert_described, assert_refused, body, core, open_admin_api, token};
use gp247_core::kernel::StoreId;
use gp247_shop::compat_foundation::application::currency_rebase::rebase;
use gp247_shop::compat_foundation::application::stock::{return_stock, sale_settings, take_stock};
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::storefront::{ROOT, create, product, shop_ready};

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

/// Aliases of a list of products.
fn aliases(list: &Value) -> Vec<&str> {
    let rows = list["data"].as_array().expect("a list");
    rows.iter().map(|row| row["alias"].as_str().expect("alias")).collect()
}

/// Product `alias` that last changed at `at`.
async fn changed(alias: &str, at: &str) -> String {
    let id = product(ROOT, alias, alias, "5").await;
    db::query!("UPDATE gp247_shop_product SET updated_at = {at}::text::timestamp WHERE id = {id}")
        .update()
        .await
        .expect("set the time");
    id
}

/// Records come in the order they changed; the end of one page is the start of the next, even among equal times.
#[laravel::test(app = create)]
async fn changes_come_in_order_page_after_page(app: Application) {
    let amy = ready(&app).await;
    changed("old", "2026-10-01 00:00:00").await;
    changed("last", "2026-10-31 09:00:00").await;
    for alias in ["same-a", "same-b", "same-c"] {
        changed(alias, "2026-10-31 08:00:00").await;
    }
    let mut path = "/product/list?updated_since=2026-10-31T15:00:00%2B07:00&page[size]=2".to_owned();
    let mut seen: Vec<String> = Vec::new();
    for page in 1..=2 {
        let list = read(&app, &amy, &path).await;
        seen.extend(aliases(&list).into_iter().map(str::to_owned));
        assert_eq!(list["meta"]["per_page"], 2);
        assert_eq!(list["meta"]["has_more"], page == 1);
        assert_eq!(list["links"]["next"].is_null(), page == 2);
        if let Some(next) = list["links"]["next"].as_str() {
            path = next
                .split_once("/api/v2/core")
                .expect("an address of the API")
                .1
                .to_owned();
        } else {
            assert_eq!(list["meta"]["sync_until"], "2026-10-31T09:00:00+00:00");
        }
    }
    seen.sort();
    assert_eq!(seen, ["last", "same-a", "same-b", "same-c"]);

    let until = read(&app, &amy, "/product/list?updated_since=2026-10-31T09:00:00Z").await;
    assert_eq!(aliases(&until), ["last"], "the moment named counts too");
    let nothing = read(&app, &amy, "/product/list?updated_since=2030-01-01").await;
    assert_eq!(nothing["data"], json!([]));
    assert_eq!(
        nothing["meta"],
        json!({ "per_page": 20, "next_after": null, "has_more": false, "sync_until": null })
    );
}

/// Filters, chosen fields and the reader's rights hold as in any list.
#[laravel::test(app = create)]
async fn the_rest_of_the_list_stays_as_it_is(app: Application) {
    let amy = ready(&app).await;
    changed("on", "2026-10-31 08:00:00").await;
    let off = changed("off", "2026-10-31 08:00:00").await;
    db::query!("UPDATE gp247_shop_product SET status = 0 WHERE id = {off}")
        .update()
        .await
        .expect("switch off");
    let list = read(
        &app,
        &amy,
        "/product/list?updated_since=2026-10-31&filter[status]=0&fields[product]=alias",
    )
    .await;
    assert_eq!(aliases(&list), ["off"]);
    assert!(list["data"][0].get("price").is_none() && list["data"][0].get("updated_at").is_none());
    let whole = read(&app, &amy, "/product/list?updated_since=2026-10-31&filter[status]=1").await;
    assert_described(&whole["data"][0], "Product");
    for kind in ["category", "brand", "supplier", "customer", "order", "banner", "page"] {
        read(&app, &amy, &format!("/{kind}/list?updated_since=2026-10-31")).await;
    }
}

/// A record changed this very moment waits: another one, changed a little earlier, may still be on its way.
#[laravel::test(app = create)]
async fn a_change_is_read_once_it_settled(app: Application) {
    let amy = ready(&app).await;
    app.freeze_second();
    let now = laravel::now().datetime();
    changed("mug", &now.strftime("%Y-%m-%d %H:%M:%S").to_string()).await;
    let since = "/product/list?updated_since=2026-01-01";
    app.travel(4.seconds());
    assert_eq!(read(&app, &amy, since).await["data"], json!([]));
    app.travel(1.seconds());
    assert_eq!(aliases(&read(&app, &amy, since).await), ["mug"]);
}

/// What cannot go together is refused by name; the public list knows nothing of it.
#[laravel::test(app = create)]
async fn a_request_that_cannot_be_followed_is_refused(app: Application) {
    let amy = ready(&app).await;
    for query in [
        "updated_since=soon",
        "updated_since=2026-10-31&sort=price",
        "updated_since=2026-10-31&page[number]=2",
        "updated_since=2026-10-31&page[after]=nonsense",
        "page[after]=MjAyNi0xMC0zMSAwODowMDowMHw5ZjBj",
    ] {
        let answer = app.get(core(&format!("/product/list?{query}"))).token(&amy).await;
        assert_refused(&answer, 422, "validation_failed");
    }
    changed("mug", "2026-10-01 00:00:00").await;
    let public = app.get("/api/v2/front/product/list?updated_since=2030-01-01").await;
    public.assert_ok();
    assert_eq!(aliases(&body(&public)), ["mug"]);
}

/// A sale, a return and a new base currency move the time of change, so whoever follows the list hears of them.
#[laravel::test(app = create)]
async fn a_sale_counts_as_a_change(app: Application) {
    let amy = ready(&app).await;
    let old = "2020-01-01 00:00:00";
    let (sold, returned) = (changed("sold", old).await, changed("returned", old).await);
    changed("still", old).await;
    let since = "/product/list?updated_since=2021-01-01";
    assert_eq!(aliases(&read(&app, &amy, since).await), Vec::<&str>::new());
    let settings = sale_settings(&StoreId::root()).await.expect("settings");
    let one = Decimal::from(1);
    assert!(take_stock(&sold, &one, &settings).await.expect("take"));
    assert!(return_stock(&returned, &one).await.expect("return"));
    app.travel(6.seconds());
    let list = read(&app, &amy, since).await;
    let mut moved = aliases(&list);
    moved.sort_unstable();
    assert_eq!(moved, ["returned", "sold"]);
    app.travel_back();
    rebase("VND", &"0.00004".parse().expect("rate")).await.expect("rebase");
    app.travel(6.seconds());
    assert_eq!(read(&app, &amy, since).await["data"].as_array().map(Vec::len), Some(3));
}
