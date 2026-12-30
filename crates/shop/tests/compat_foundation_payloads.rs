//! Feature-Test: hostile text entering through the search, the filters, an order, a customer's account and the names of the
//! catalog is shown as text and searched as text — it never becomes markup that runs, an SQL error or a wider result.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-xss-sqli-payload-regression

mod support;

use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use support::checkout::{Browser, CASH, checkout_ready};
use support::customer::{customer, customers_ready, signed_in};
use support::storefront::{ROOT, brand, category, index_ready, product, product_with, shop_ready, with_brand};

/// Texts that run when printed as they are, escaped twice, or decoded once too often.
const MARKUP: [&str; 6] = [
    "<script>alert(1)</script>",
    "\"><img src=x onerror=alert(1)>",
    "</script><svg onload=alert(1)>",
    "javascript:alert(1)",
    "&lt;script&gt;alert(1)&lt;/script&gt;",
    "&#106;avascript:alert(1)",
];
/// Texts that change a query when they are pasted into it.
const QUERIES: [&str; 6] = [
    "' OR 1=1 --",
    "\" OR \"\"=\"",
    "1 UNION SELECT password FROM gp247_admin_user",
    "x; DROP TABLE gp247_shop_product",
    "%' OR '%'='",
    "\\' OR 1=1 --",
];

/// `text` as a value of an address.
fn encoded(text: &str) -> String {
    text.bytes().map(|byte| format!("%{byte:02X}")).collect()
}

/// Asserts that no payload of [`MARKUP`] became a part of the page itself.
fn assert_harmless(page: &TestResponse, from: &str) {
    let html = page.text();
    let lower = html.to_lowercase();
    for alive in [
        "<script>alert(1)",
        "<img src=x",
        "<svg onload",
        "href=\"javascript:",
        "href=\"&#106;",
        "src=\"javascript:",
        "action=\"javascript:",
    ] {
        assert!(!lower.contains(alive), "{alive} is alive on the page of {from}");
    }
}

/// Every search and filter of the storefront answers a page, keeps markup asleep and finds nothing more than it should.
#[laravel::test(app = support::storefront::create)]
async fn hostile_searches_and_filters_are_only_text(app: Application) {
    shop_ready().await;
    let shirt = product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    product(ROOT, "mug", "Mug", "5").await;
    with_brand(&shirt, &brand(ROOT, "acme", "Acme").await).await;
    for ready in [false, true] {
        if ready {
            index_ready().await;
        }
        for text in MARKUP.iter().chain(&QUERIES) {
            let typed = encoded(text);
            let page = app.get(format!("/search?keyword={typed}")).await;
            page.assert_ok().assert_dont_see("Linen shirt").assert_dont_see(">Mug<");
            assert_harmless(&page, "the search");
            for filter in ["filter_sort", "price", "brand", "page", "tag"] {
                let page = app.get(format!("/product?{filter}={typed}")).await;
                assert!(page.status().as_u16() < 500, "{filter}={text}: {}", page.status());
                assert_harmless(&page, filter);
            }
        }
    }
    app.get("/product?filter_sort=price_asc")
        .await
        .assert_ok()
        .assert_see("Linen shirt");
}

/// Names and descriptions of the catalog are printed as text; a description keeps its harmless markup only.
#[laravel::test(app = support::storefront::create)]
async fn hostile_names_of_the_catalog_are_only_text(app: Application) {
    shop_ready().await;
    for (index, text) in MARKUP.iter().enumerate() {
        let alias = format!("hostile-{index}");
        product_with(ROOT, &alias, text, "20", &format!("<p>Soft</p>{text}"), 5).await;
        category(ROOT, &format!("group-{index}"), text, "0").await;
        for path in [format!("/product/{alias}"), "/product".to_string(), "/".to_string()] {
            let page = app.get(&path).await;
            page.assert_ok();
            assert_harmless(&page, &path);
        }
        let page = app.get(format!("/product/{alias}")).await;
        page.assert_see(&format!("hostile-{index}")).assert_see("Soft");
        assert!(page.text().contains("alert(1)"), "the name is shown as text: {text}");
    }
}

/// What a customer writes about themselves comes back as text in their account.
#[laravel::test(app = support::customer::create)]
async fn a_hostile_profile_is_only_text(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    for (index, text) in MARKUP.iter().chain(&QUERIES).enumerate() {
        let saved = app
            .post("/customer/add-address")
            .with_cookies_from(&visit)
            .form([
                ("first_name", *text),
                ("last_name", *text),
                ("phone", "0901234567"),
                ("address1", *text),
                ("country", "US"),
            ])
            .await;
        saved.assert_status(303);
        // The shop takes tags out of plain texts, so some are kept in another form; all must be kept.
        let all = laravel::db::query!("SELECT COUNT(*) FROM gp247_shop_customer_address")
            .scalar::<i64>()
            .await
            .expect("count")
            .unwrap_or_default();
        assert_eq!(all, i64::try_from(index).unwrap() + 2, "{text}");
        let page = app.get("/customer/address-list").with_cookies_from(&visit).await;
        page.assert_ok();
        assert_harmless(&page, "the address book");
    }
}

/// The name, address and note of an order are text on every page of the checkout and on the order itself.
#[laravel::test(app = support::checkout::create)]
async fn a_hostile_order_is_only_text(app: Application) {
    checkout_ready().await;
    product(ROOT, "mug", "Mug", "5").await;
    for text in MARKUP.into_iter().chain(["' OR 1=1 --"]) {
        let mut guest = Browser::new(&app);
        guest.add("PRD-mug", "1").await;
        guest
            .address(&[("first_name", text), ("address1", text), ("comment", text)])
            .await
            .assert_status(303);
        guest.delivery().await;
        guest.payment(CASH).await;
        let confirmed = guest.confirmation().await;
        for alive in ["<script>alert(1)", "<img src=x", "<svg onload"] {
            assert!(!confirmed.html.to_lowercase().contains(alive), "{alive}");
        }
        let placed = guest.place(&confirmed).await;
        placed.assert_status(303);
        let shown = guest.get(&support::checkout::goes_to(&placed)).await;
        assert!(shown.status().as_u16() < 400, "{}", shown.status());
        assert_harmless(&shown, "the order");
    }
}
