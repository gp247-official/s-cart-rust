//! Feature-Test: what visitors read of the catalog through REST API v2 — the products the shop shows, at the prices it
//! charges, without anything that is for the staff only.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-v2-query-parameters
// @aidlc-story US-CMP-api-public-field-allowlist
// @aidlc-story US-CMP-api-sparse-fieldsets
// @aidlc-story US-CMP-api-include-relations
// @aidlc-story US-CMP-api-conditional-get
// @aidlc-story US-CMP-api-public-cache-control
// @aidlc-story US-api-commerce-product-purchase-data
// @aidlc-adr ADR-compat-foundation-api-resource-contract

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use api::{assert_described, assert_refused, body, data};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::storefront::{
    ROOT, VENDOR, VENDOR_DOMAIN, attribute_group, brand, category, create, in_category, index_ready, option, product,
    product_with, promotion, setting, shop_ready, vendor_store, with_brand,
};

/// Path of a route of the visitors' API.
fn front(path: &str) -> String {
    format!("/api/v2/front{path}")
}

/// The answer to `path`, which must be there.
async fn read(app: &Application, path: &str) -> Value {
    let answer = app.get(front(path)).await;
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

/// Header `name` of an answer.
fn header(answer: &TestResponse, name: &str) -> String {
    let value = answer
        .headers()
        .get(name)
        .map(|value| value.to_str().expect("text").to_owned());
    value.unwrap_or_default()
}

/// Runs `sql`, written in the test itself.
async fn run(sql: &'static str) {
    db::default_connection()
        .expect("database")
        .query(sql)
        .update()
        .await
        .expect("prepared");
}

/// A visitor is told what the page of the product shows, and nothing the shop keeps to itself.
#[laravel::test(app = create)]
async fn a_visitor_reads_a_product_as_the_shop_sells_it(app: Application) {
    shop_ready().await;
    let shirt = product_with(ROOT, "shirt", "Shirt", "19.90", "Cotton", 3).await;
    promotion(&shirt, "15").await;
    let tops = category(ROOT, "tops", "Tops", "0").await;
    in_category(&shirt, &tops).await;
    let acme = brand(ROOT, "acme", "Acme").await;
    with_brand(&shirt, &acme).await;
    let size = attribute_group(ROOT, "Size").await;
    option(&shirt, &size, "M", "0").await;
    option(&shirt, &size, "XL", "2.5").await;
    run("UPDATE gp247_shop_product SET cost = 7, supplier_id = 'SUP-1', date_available = '2026-12-01', weight = 0.25")
        .await;
    run("UPDATE gp247_shop_product_description SET content = '<p>Soft</p><script>steal()</script>'").await;
    run("INSERT INTO gp247_shop_product_image (id, image, product_id) VALUES ('IMG-1', '/data/product/back.png', 'PRD-shirt')").await;

    let told = read(&app, "/product/detail/PRD-shirt?include=brand,categories,images").await["data"].clone();
    assert_described(&told, "Product");
    assert_eq!((&told["sku"], &told["name"]), (&json!("SHIRT"), &json!("Shirt")));
    assert_eq!((&told["price"], &told["price_final"]), (&json!(19.9), &json!(15)));
    assert_eq!(
        (&told["weight"], &told["date_available"]),
        (&json!(0.25), &json!("2026-12-01"))
    );
    assert_eq!(told["stock_status"], "in_stock");
    assert_eq!(told["category_ids"], json!([tops]));
    assert_eq!(told["images"], json!(["/data/product/back.png"]));
    assert_eq!(
        told["attributes"],
        json!([{ "group_id": size, "name": "Size", "required": true,
                 "options": [{ "value": "M", "add_price": 0 }, { "value": "XL", "add_price": 2.5 }] }])
    );
    let content = told["content"].as_str().expect("content");
    assert!(content.contains("Soft") && !content.contains("script"), "{content}");
    let sizes = &told["image_sizes"];
    assert!(
        sizes["original"]
            .as_str()
            .is_some_and(|url| url.starts_with("http") && url.ends_with("no-image.png"))
    );
    assert!(
        told["created_at"]
            .as_str()
            .is_some_and(|at| at.ends_with("+00:00") && at.len() == 25),
        "{told}"
    );
    for kept in [
        "cost",
        "stock",
        "sold",
        "status",
        "approve",
        "supplier_id",
        "view",
        "sort",
        "upc",
    ] {
        assert!(told.get(kept).is_none(), "{kept} is not for visitors");
    }
}

/// A picture of the library comes with the small one made of it, or alone while there is none.
#[laravel::test(app = create)]
async fn a_picture_comes_with_its_small_one(app: Application) {
    shop_ready().await;
    product(ROOT, "shirt", "Shirt", "10").await;
    run("UPDATE gp247_shop_product SET image = '/data/product/front.png'").await;
    let disk = laravel::storage::fake("media").expect("fake media disk");
    let sizes = async || read(&app, "/product/list").await["data"][0]["image_sizes"].clone();
    let alone = sizes().await;
    assert_eq!(alone["original"], alone["thumb"]);
    disk.put("product/thumbs/front.png.jpg", "small")
        .await
        .expect("the small picture");
    let both = sizes().await;
    assert!(
        both["original"]
            .as_str()
            .is_some_and(|url| url.ends_with("/data/product/front.png"))
    );
    assert!(
        both["thumb"]
            .as_str()
            .is_some_and(|url| url.ends_with("/data/product/thumbs/front.png.jpg")),
        "{both}"
    );
}

/// Products of another shop, switched off, waiting for approval or without a text are not there, by list or by id.
#[laravel::test(app = create)]
async fn what_the_shop_does_not_show_is_not_there(app: Application) {
    shop_ready().await;
    vendor_store().await;
    let shown = product(ROOT, "shown", "Shown", "1").await;
    product(ROOT, "off", "Off", "1").await;
    product(ROOT, "waiting", "Waiting", "1").await;
    product(ROOT, "untold", "Untold", "1").await;
    product(VENDOR, "theirs", "Theirs", "1").await;
    run("UPDATE gp247_shop_product SET status = 0 WHERE alias = 'off'").await;
    run("UPDATE gp247_shop_product SET approve = 0 WHERE alias = 'waiting'").await;
    run("UPDATE gp247_shop_product_description SET lang = 'fr' WHERE product_id = 'PRD-untold'").await;

    let list = read(&app, "/product/list").await;
    assert_eq!(ids(&list), [shown.as_str()]);
    assert_eq!(
        list["meta"],
        json!({ "current_page": 1, "per_page": 20, "total": 1, "last_page": 1 })
    );
    for hidden in ["PRD-off", "PRD-waiting", "PRD-untold", "PRD-theirs", "PRD-none", "%00"] {
        let answer = app.get(front(&format!("/product/detail/{hidden}"))).await;
        assert_refused(&answer, 404, "not_found");
    }
}

/// A shop that hides products it has run out of hides them here; one that sells them anyway says they can be had.
#[laravel::test(app = create)]
async fn stock_is_told_as_the_shop_handles_it(app: Application) {
    shop_ready().await;
    let gone = product_with(ROOT, "gone", "Gone", "1", "", 0).await;
    let list = read(&app, "/product/list").await;
    assert_eq!(
        (ids(&list), &list["data"][0]["stock_status"]),
        (vec![gone.as_str()], &json!("out_of_stock"))
    );
    setting("product_buy_out_of_stock", "1").await;
    assert_eq!(read(&app, "/product/list").await["data"][0]["stock_status"], "in_stock");
    setting("product_display_out_of_stock", "0").await;
    assert!(ids(&read(&app, "/product/list").await).is_empty());
}

/// A shop that gives its prices on request gives none away here.
#[laravel::test(app = create)]
async fn hidden_prices_stay_hidden(app: Application) {
    shop_ready().await;
    let shirt = product(ROOT, "shirt", "Shirt", "19.90").await;
    let size = attribute_group(ROOT, "Size").await;
    option(&shirt, &size, "XL", "2.5").await;
    setting("product_price", "0").await;
    let told = read(&app, "/product/list").await["data"][0].clone();
    assert_eq!((&told["price"], &told["price_final"]), (&Value::Null, &Value::Null));
    assert_eq!(
        told["attributes"][0]["options"][0],
        json!({ "value": "XL", "add_price": null })
    );
}

/// Nor can they be found out by asking which products cost less than an amount, or in what order of price they come.
#[laravel::test(app = create)]
async fn hidden_prices_cannot_be_guessed(app: Application) {
    shop_ready().await;
    product(ROOT, "shirt", "Shirt", "19.90").await;
    setting("product_price", "0").await;
    for query in [
        "filter[price_max]=20",
        "filter[price_min]=1",
        "sort=price",
        "sort=-price",
    ] {
        let answer = app.get(front(&format!("/product/list?{query}"))).await;
        assert_refused(&answer, 422, "validation_failed");
    }
    assert_eq!(read(&app, "/product/list?sort=-created_at").await["meta"]["total"], 1);
}

/// The domain asked decides which shop answers.
#[laravel::test(app = create)]
async fn each_domain_answers_for_its_own_shop(app: Application) {
    shop_ready().await;
    vendor_store().await;
    product(ROOT, "ours", "Ours", "1").await;
    let theirs = product(VENDOR, "theirs", "Theirs", "1").await;
    let brand = brand(VENDOR, "their-brand", "Their brand").await;
    let there = |path: &str| format!("http://{VENDOR_DOMAIN}/api/v2/front{path}");
    let list = body(&app.get(there("/product/list")).await);
    assert_eq!(ids(&list), [theirs.as_str()]);
    assert!(
        list["links"]["first"]
            .as_str()
            .is_some_and(|url| url.contains(VENDOR_DOMAIN))
    );
    assert_eq!(ids(&body(&app.get(there("/brand/list")).await)), [brand.as_str()]);
    assert_refused(&app.get(there("/product/detail/PRD-ours")).await, 404, "not_found");
}

/// Pages follow one another without repeating or skipping a product, and link to each other.
#[laravel::test(app = create)]
async fn a_list_is_read_page_by_page(app: Application) {
    shop_ready().await;
    for (alias, price) in [("a", "3"), ("b", "1"), ("c", "2"), ("d", "2"), ("e", "9")] {
        product(ROOT, alias, alias, price).await;
    }
    let first = read(&app, "/product/list?sort=-price&page[size]=2&filter[price_max]=5").await;
    assert_eq!(ids(&first), ["PRD-a", "PRD-c"]);
    assert_eq!(
        first["meta"],
        json!({ "current_page": 1, "per_page": 2, "total": 4, "last_page": 2 })
    );
    assert_eq!(first["links"]["prev"], Value::Null);
    let next = first["links"]["next"].as_str().expect("a next page");
    let path = &next[next.find("/api/").expect("path")..];
    let answer = app.get(path).await;
    let second = body(&answer);
    assert_eq!(
        ids(&second),
        ["PRD-d", "PRD-b"],
        "the link keeps the filter and the order: {path}"
    );
    assert_eq!(second["links"]["next"], Value::Null);
    let past = read(&app, "/product/list?page[number]=99").await;
    assert_eq!((ids(&past).len(), &past["meta"]["total"]), (0, &json!(5)));
}

/// Filters and search find what the shop's own pages find, by SKU too, before and after the search index is ready.
#[laravel::test(app = create)]
async fn products_are_filtered_and_searched(app: Application) {
    shop_ready().await;
    let shirt = product(ROOT, "tee-1", "Red cotton shirt", "10").await;
    let shoes = product(ROOT, "shoe-1", "Red shoes", "50").await;
    let tops = category(ROOT, "tops", "Tops", "0").await;
    in_category(&shirt, &tops).await;
    let acme = brand(ROOT, "acme", "Acme").await;
    with_brand(&shoes, &acme).await;
    for (query, found) in [
        (format!("filter[category_id]={tops}"), vec![shirt.as_str()]),
        (format!("filter[brand_id]={acme}"), vec![shoes.as_str()]),
        ("filter[price_min]=10.01".to_owned(), vec![shoes.as_str()]),
        ("filter[kind]=2".to_owned(), vec![]),
    ] {
        assert_eq!(
            ids(&read(&app, &format!("/product/list?{query}")).await),
            found,
            "{query}"
        );
    }
    let search = async |term: &str| {
        let list = read(&app, &format!("/product/list?q={term}")).await;
        ids(&list).into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    for ready in [false, true] {
        if ready {
            index_ready().await;
        }
        assert_eq!(search("cotton").await, [shirt.as_str()], "index ready: {ready}");
        assert_eq!(search("SHOE-1").await, [shoes.as_str()], "by SKU, index ready: {ready}");
        assert_eq!(search("red").await.len(), 2);
        assert!(
            search("%25").await.is_empty(),
            "a wildcard is a character like any other"
        );
    }
}

/// A product is found by its name in any language, or only in the one asked for; before and after the index is ready.
#[laravel::test(app = create)]
async fn a_search_reads_every_language_unless_one_is_asked_for(app: Application) {
    shop_ready().await;
    let shirt = product(ROOT, "shirt", "Shirt", "10").await;
    run("INSERT INTO gp247_admin_language (name, code, status, sort) SELECT 'Tiếng Việt', 'vi', 1, 1 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'vi')").await;
    run("UPDATE gp247_admin_language SET status = 1 WHERE code = 'vi'").await;
    run("INSERT INTO gp247_shop_product_description (product_id, lang, name) VALUES ('PRD-shirt', 'vi', 'Khoác gió')")
        .await;
    for ready in [false, true] {
        if ready {
            index_ready().await;
        }
        for (query, found) in [
            ("q=khoác", 1),
            ("q=khoác&lang=vi", 1),
            ("q=khoác&lang=en", 0),
            ("q=shirt&lang=vi", 1),
        ] {
            let list = read(&app, &format!("/product/list?{query}")).await;
            assert_eq!(list["meta"]["total"], found, "{query}, index ready: {ready}");
            assert!(ids(&list).iter().all(|id| *id == shirt));
        }
    }
}

/// The best match comes first, unless another order is asked for.
#[laravel::test(app = create)]
async fn the_best_match_comes_first(app: Application) {
    shop_ready().await;
    let named = product(ROOT, "z-1", "Lamp", "10").await;
    let told = product_with(ROOT, "a-1", "Table", "5", "Goes with a lamp", 3).await;
    index_ready().await;
    assert_eq!(
        ids(&read(&app, "/product/list?q=lamp").await),
        [named.as_str(), told.as_str()]
    );
    assert_eq!(
        ids(&read(&app, "/product/list?q=lamp&sort=price").await),
        [told.as_str(), named.as_str()]
    );
}

/// An unknown or malformed parameter is refused with what may be sent.
#[laravel::test(app = create)]
async fn a_mistyped_parameter_is_not_ignored(app: Application) {
    shop_ready().await;
    for (query, field) in [
        ("filter[status]=0", "filter"),
        ("filter[price_min]=abc", "filter"),
        ("sort=cost", "sort"),
        ("include=supplier", "include"),
        ("fields[product]=cost", "fields"),
    ] {
        let answer = app.get(front(&format!("/product/list?{query}"))).await;
        assert_refused(&answer, 422, "validation_failed");
        assert!(body(&answer)["errors"][field][0].is_string(), "{query}");
    }
}

/// An application takes only the fields it needs, and gets the brand and the categories in the same answer when it asks.
#[laravel::test(app = create)]
async fn an_application_chooses_what_it_is_sent(app: Application) {
    shop_ready().await;
    let shirt = product(ROOT, "shirt", "Shirt", "10").await;
    let (tops, secret) = (
        category(ROOT, "tops", "Tops", "0").await,
        category(ROOT, "secret", "Secret", "0").await,
    );
    in_category(&shirt, &tops).await;
    in_category(&shirt, &secret).await;
    run("UPDATE gp247_shop_category SET status = 0 WHERE alias = 'secret'").await;
    let acme = brand(ROOT, "acme", "Acme").await;
    with_brand(&shirt, &acme).await;

    let small = read(&app, "/product/list?fields[product]=name,price").await;
    assert_eq!(small["data"], json!([{ "id": shirt, "name": "Shirt", "price": 10 }]));
    let full = read(
        &app,
        "/product/list?include=brand,categories&fields[product]=brand,categories,category_ids&fields[brand]=name&fields[category]=name",
    )
    .await;
    assert_eq!(
        full["data"],
        json!([{ "id": shirt, "category_ids": [tops], "brand": { "id": acme, "name": "Acme" },
                 "categories": [{ "id": tops, "name": "Tops" }] }]),
        "a category that is switched off is not told"
    );
    run("UPDATE gp247_shop_brand SET status = 0").await;
    let without = read(&app, "/product/detail/PRD-shirt?include=brand").await;
    assert_eq!(without["data"]["brand"], Value::Null);
}

/// Texts come in the language asked for, else in that of the shop, else in one the product has.
#[laravel::test(app = create)]
async fn texts_come_in_the_language_asked_for(app: Application) {
    shop_ready().await;
    product(ROOT, "shirt", "Shirt", "10").await;
    run("INSERT INTO gp247_admin_language (name, code, status, sort) SELECT 'Tiếng Việt', 'vi', 1, 1 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'vi')").await;
    run("UPDATE gp247_admin_language SET status = 1 WHERE code = 'vi'").await;
    run("INSERT INTO gp247_shop_product_description (product_id, lang, name) VALUES ('PRD-shirt', 'vi', 'Áo')").await;
    let name = async |lang: &str| read(&app, &format!("/product/list?lang={lang}")).await["data"][0]["name"].clone();
    assert_eq!(name("vi").await, "Áo");
    assert_eq!(name("en").await, "Shirt");
    assert_eq!(name("xx").await, "Shirt", "a language the site does not have");
}

/// Categories and brands are told as the shop shows them.
#[laravel::test(app = create)]
async fn categories_and_brands_are_listed(app: Application) {
    shop_ready().await;
    vendor_store().await;
    let tops = category(ROOT, "tops", "Tops", "0").await;
    let shirts = category(ROOT, "shirts", "Shirts", &tops).await;
    category(ROOT, "old", "Old", "0").await;
    category(VENDOR, "theirs", "Theirs", "0").await;
    run("UPDATE gp247_shop_category SET status = 0 WHERE alias = 'old'").await;
    let acme = brand(ROOT, "acme", "Acme").await;
    brand(VENDOR, "their-brand", "Their brand").await;

    assert_eq!(read(&app, "/category/list").await["meta"]["total"], 2);
    let below = read(&app, &format!("/category/list?filter[parent]={tops}")).await;
    assert_eq!(
        (ids(&below), &below["data"][0]["name"]),
        (vec![shirts.as_str()], &json!("Shirts"))
    );
    assert_eq!(ids(&read(&app, "/category/list?q=top").await), [tops.as_str()]);
    assert_refused(&app.get(front("/category/detail/CAT-old")).await, 404, "not_found");
    assert_eq!(ids(&read(&app, "/brand/list?sort=name").await), [acme.as_str()]);
    let acme = read(&app, "/brand/detail/BRA-acme").await["data"].clone();
    assert_eq!(acme["name"], "Acme");
    assert_described(&acme, "Brand");
    assert_described(&below["data"][0], "Category");
    assert_described(&below["meta"], "ListMeta");
    assert_described(&below["links"], "ListLinks");
    assert_refused(&app.get(front("/brand/detail/BRA-their-brand")).await, 404, "not_found");
    assert_refused(&app.get(front("/supplier/list")).await, 404, "not_found");
}

/// Asked again with the mark of the last answer, the API sends nothing while nothing changed.
#[laravel::test(app = create)]
async fn an_unchanged_answer_is_not_sent_again(app: Application) {
    shop_ready().await;
    product(ROOT, "shirt", "Shirt", "10").await;
    let first = app.get(front("/product/list")).await;
    let mark = header(&first, "etag");
    assert_eq!(header(&first, "cache-control"), "public, max-age=0");
    assert!(header(&first, "vary").contains("Authorization"));
    let again = app
        .get(front("/product/list"))
        .header("if-none-match", mark.as_str())
        .await;
    assert_eq!((again.status().as_u16(), again.text().len()), (304, 0));
    assert_eq!(header(&again, "cache-control"), "public, max-age=0");
    run("UPDATE gp247_shop_product SET price = 11").await;
    let changed = app
        .get(front("/product/list"))
        .header("if-none-match", mark.as_str())
        .await;
    assert_eq!(
        (changed.status().as_u16(), &data(&changed)[0]["price"]),
        (200, &json!(11))
    );
}

/// A shared cache keeps nothing that was for one caller, nor a refusal.
#[laravel::test(app = create)]
async fn a_shared_cache_keeps_only_what_everybody_may_have(app: Application) {
    shop_ready().await;
    let signed = app
        .get(front("/product/list"))
        .header("authorization", "Bearer x")
        .await;
    assert_eq!(header(&signed, "cache-control"), "private, no-store");
    let missing = app.get(front("/product/detail/none")).await;
    assert_eq!(header(&missing, "cache-control"), "private, no-store");
}
