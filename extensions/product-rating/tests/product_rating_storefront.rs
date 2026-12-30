//! Feature-Test: customers review products on the product page — signed in, once per purchase when the store
//! requires one, moderated by default, able to change or remove their own review — and the page shows only the
//! approved reviews with their average, and nothing at all while the plugin is off.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-login-required
// @aidlc-story US-product-rating-submit-review
// @aidlc-story US-product-rating-require-purchase
// @aidlc-story US-product-rating-per-order-entitlement
// @aidlc-story US-product-rating-scale
// @aidlc-story US-product-rating-customer-edit-delete
// @aidlc-story US-product-rating-list-reviews
// @aidlc-story US-product-rating-storefront-hook
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

mod support;

use gp247_core::testing::bundled::switch_plugin;
use gp247_product_rating::CONFIG_KEY;
use gp247_product_rating::application::settings::{AUTO_APPROVE, RATING_MAX, REQUIRE_PURCHASED};
use gp247_shop::shop_admin::domain::order::status::{CANCELED, DONE, FAILED};
use laravel::testing::prelude::*;
use support::{create, customer, order, page, product, ready, review, reviews, setting, signed_in};

const SUBMIT: &str = "/product-rating/review";

/// A visitor sees the reviews but is asked to sign in; posting without signing in goes to the sign-in page.
#[laravel::test(app = create)]
async fn a_visitor_is_asked_to_sign_in_before_reviewing(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let page = app.get(page("shirt")).await;
    page.assert_ok()
        .assert_see(r#"data-testid="product-rating-box""#)
        .assert_see(r#"data-testid="product-rating-refusal""#)
        .assert_see("Sign in to review this product.");
    assert!(!page.text().contains(r#"data-testid="product-rating-form""#));
    let answer = app
        .post(SUBMIT)
        .form([("product_id", shirt.as_str()), ("rating", "5")])
        .await;
    assert!(answer.status() == 302 || answer.status() == 303, "{}", answer.status());
    assert!(reviews(&shirt).await.is_empty());
}

/// A customer who bought the product writes a review; it waits for the shop and does not show yet.
#[laravel::test(app = create)]
async fn a_customer_who_bought_the_product_reviews_it_and_it_waits_for_moderation(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let bought = order(&ana, &shirt, DONE).await;
    let browser = signed_in(&app, "ana@example.test").await;
    app.get(page("shirt"))
        .with_cookies_from(&browser)
        .await
        .assert_ok()
        .assert_see(r#"data-testid="product-rating-form""#);
    app.post(SUBMIT)
        .with_cookies_from(&browser)
        .form([
            ("product_id", shirt.as_str()),
            ("rating", "4"),
            ("content", "  Fits well <b>!</b> "),
        ])
        .await
        .assert_status(303);
    assert_eq!(reviews(&shirt).await, [("Ana Lee".to_string(), 4, 0, bought, false)]);
    let after = app.get(page("shirt")).with_cookies_from(&browser).await;
    after
        .assert_ok()
        .assert_see("No reviews yet")
        .assert_see("Waiting for moderation");
}

/// A customer who never bought the product is told so; a cancelled or failed order does not count.
#[laravel::test(app = create)]
async fn only_a_real_purchase_entitles_a_review(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    order(&ana, &shirt, CANCELED).await;
    order(&ana, &shirt, FAILED).await;
    let browser = signed_in(&app, "ana@example.test").await;
    app.get(page("shirt"))
        .with_cookies_from(&browser)
        .await
        .assert_see("Only customers who bought this product can review it.");
    app.post(SUBMIT)
        .with_cookies_from(&browser)
        .form([("product_id", shirt.as_str()), ("rating", "5")])
        .await
        .assert_status(303);
    assert!(reviews(&shirt).await.is_empty());
}

/// Each qualifying order gives one review, oldest first; after that the customer is told they already reviewed.
#[laravel::test(app = create)]
async fn each_order_gives_exactly_one_review(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let first = order(&ana, &shirt, DONE).await;
    let second = order(&ana, &shirt, DONE).await;
    let browser = signed_in(&app, "ana@example.test").await;
    for rating in ["5", "3", "1"] {
        app.post(SUBMIT)
            .with_cookies_from(&browser)
            .form([("product_id", shirt.as_str()), ("rating", rating)])
            .await
            .assert_status(303);
    }
    let orders: Vec<String> = reviews(&shirt).await.into_iter().map(|r| r.3).collect();
    assert_eq!(orders, [first, second]);
    app.get(page("shirt"))
        .with_cookies_from(&browser)
        .await
        .assert_see("You have already reviewed each of your purchases of this product.");
}

/// Without a purchase required, each customer writes one review per product, approved at once when the store
/// says so; a ten-star store takes ratings up to ten.
#[laravel::test(app = create)]
async fn without_a_purchase_required_one_review_per_customer_on_the_store_scale(app: Application) {
    ready().await;
    setting(REQUIRE_PURCHASED, "0").await;
    setting(AUTO_APPROVE, "1").await;
    setting(RATING_MAX, "10").await;
    let shirt = product("shirt", "Shirt").await;
    customer("ana@example.test", "Ana").await;
    let browser = signed_in(&app, "ana@example.test").await;
    for rating in ["11", "9", "8"] {
        app.post(SUBMIT)
            .with_cookies_from(&browser)
            .form([("product_id", shirt.as_str()), ("rating", rating)])
            .await
            .assert_status(303);
    }
    assert_eq!(
        reviews(&shirt).await,
        [("Ana Lee".to_string(), 9, 1, String::new(), false)]
    );
    app.get(page("shirt"))
        .await
        .assert_ok()
        .assert_see("<strong>9.0</strong>")
        .assert_see("9.0 out of 10");
}

/// A customer changes their review (it waits for the shop again) and removes it (its order stays used); nobody
/// touches another customer's review.
#[laravel::test(app = create)]
async fn customers_change_and_remove_only_their_own_review(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let bob = customer("bob@example.test", "Bob").await;
    let bought = order(&ana, &shirt, DONE).await;
    let id = review(&shirt, &ana, "Ana Lee", 2, 1, &bought).await;
    let ana_browser = signed_in(&app, "ana@example.test").await;
    let bob_browser = signed_in(&app, "bob@example.test").await;
    app.post(format!("/product-rating/review/{id}/update"))
        .with_cookies_from(&bob_browser)
        .form([("rating", "1"), ("content", "hijacked")])
        .await
        .assert_not_found();
    app.post(format!("/product-rating/review/{id}/update"))
        .with_cookies_from(&ana_browser)
        .form([("rating", "5"), ("content", "Better after washing")])
        .await
        .assert_status(303);
    assert_eq!(
        reviews(&shirt).await,
        [("Ana Lee".to_string(), 5, 0, bought.clone(), false)]
    );
    app.post(format!("/product-rating/review/{id}/delete"))
        .with_cookies_from(&bob_browser)
        .await
        .assert_not_found();
    app.post(format!("/product-rating/review/{id}/delete"))
        .with_cookies_from(&ana_browser)
        .await
        .assert_status(303);
    assert_eq!(reviews(&shirt).await, [("Ana Lee".to_string(), 5, 0, bought, true)]);
    app.post(SUBMIT)
        .with_cookies_from(&ana_browser)
        .form([("product_id", shirt.as_str()), ("rating", "1")])
        .await
        .assert_status(303);
    assert_eq!(reviews(&shirt).await.len(), 1, "a removed review keeps its order used");
    let content = laravel::db::query!("SELECT content FROM gp247_product_review WHERE id = {id}")
        .scalar::<Option<String>>()
        .await
        .expect("content")
        .flatten();
    assert_eq!(content, None, "the text the customer took back is erased");
    let _ = bob;
}

/// The product page shows only approved reviews, with the average, the shop's reply and the purchase badge.
#[laravel::test(app = create)]
async fn the_product_page_shows_only_approved_reviews_with_their_average(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let bob = customer("bob@example.test", "Bob").await;
    let cid = customer("cid@example.test", "Cid").await;
    review(&shirt, &ana, "Ana <script>", 5, 1, "ORD-a").await;
    review(&shirt, &bob, "Bob Lee", 4, 1, "").await;
    review(&shirt, &cid, "Cid Hidden", 1, 0, "ORD-c").await;
    laravel::db::query!("UPDATE gp247_product_review SET reply_content = 'Thank you!' WHERE customer_id = {ana}")
        .update()
        .await
        .expect("reply");
    let page = app.get(page("shirt")).await;
    page.assert_ok()
        .assert_see("<strong>4.5</strong>")
        .assert_see("2 reviews")
        .assert_see("Ana &lt;script&gt;")
        .assert_see("Verified purchase")
        .assert_see("Thank you!");
    assert!(!page.text().contains("Cid Hidden"));
    assert!(!page.text().contains("Ana <script>"));
}

/// Reviews come five per page with links to the next and previous pages.
#[laravel::test(app = create)]
async fn reviews_come_five_per_page(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    for n in 0..7 {
        let id = customer(&format!("c{n}@example.test"), &format!("C{n}")).await;
        review(&shirt, &id, &format!("Reviewer {n}"), 5, 1, "").await;
    }
    let first = app.get(page("shirt")).await;
    first
        .assert_ok()
        .assert_see("1 / 2")
        .assert_see(r#"data-testid="product-rating-next""#);
    let second = app.get(format!("{}?review_page=2", page("shirt"))).await;
    second
        .assert_ok()
        .assert_see("2 / 2")
        .assert_see(r#"data-testid="product-rating-prev""#);
    assert_eq!(second.text().matches("gp247-rating__item").count(), 2);
}

/// Turned off, the plugin shows nothing on the product page and its forms are gone; the reviews stay.
#[laravel::test(app = create)]
async fn turned_off_the_plugin_shows_nothing_and_its_forms_are_gone(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    review(&shirt, &ana, "Ana Lee", 5, 1, "").await;
    switch_plugin(CONFIG_KEY, false).await;
    let page = app.get(page("shirt")).await;
    page.assert_ok();
    assert!(!page.text().contains("product-rating-box"));
    app.post(SUBMIT)
        .form([("product_id", shirt.as_str()), ("rating", "5")])
        .await
        .assert_not_found();
    assert_eq!(reviews(&shirt).await.len(), 1, "the data stays");
}

/// Too many review forms from one customer in an hour are refused.
#[laravel::test(app = create)]
async fn too_many_review_forms_in_an_hour_are_refused(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    customer("ana@example.test", "Ana").await;
    let browser = signed_in(&app, "ana@example.test").await;
    let mut statuses = Vec::new();
    for _ in 0..11 {
        statuses.push(
            app.post(SUBMIT)
                .with_cookies_from(&browser)
                .form([("product_id", shirt.as_str()), ("rating", "5")])
                .await
                .status(),
        );
    }
    assert!(statuses[..10].iter().all(|status| *status == 303), "{statuses:?}");
    assert_eq!(statuses[10], 429);
}

/// A captcha accepting the answer `42` (stands for the store's captcha plugin).
struct FortyTwo;

impl gp247_core::plugin_manager::application::capabilities::CaptchaProvider for FortyTwo {
    fn widget<'a>(
        &'a self,
        page: &'a str,
    ) -> gp247_core::plugin_manager::application::kinds::KindFuture<
        'a,
        Option<gp247_core::plugin_manager::application::capabilities::CaptchaWidget>,
    > {
        Box::pin(async move {
            Some(gp247_core::plugin_manager::application::capabilities::CaptchaWidget {
                html: format!(r#"<input name="answer" data-page="{page}">"#),
                field: "answer".into(),
            })
        })
    }

    fn verify<'a>(
        &'a self,
        response: &'a str,
        _ip: Option<&'a str>,
    ) -> gp247_core::plugin_manager::application::kinds::KindFuture<'a, bool> {
        Box::pin(async move { response == "42" })
    }
}

/// Registers [`FortyTwo`] as the captcha `FortyTwo`.
struct Captcha;

impl laravel::foundation::ServiceProvider for Captcha {
    fn config(&self, config: &mut laravel::config::Config, _env: &laravel::config::Env) {
        use gp247_core::plugin_manager::application::capabilities::{
            CaptchaCapability, ProviderOwner, RegisteredProvider, register_provider,
        };
        register_provider::<CaptchaCapability>(
            config,
            RegisteredProvider {
                id: "FortyTwo".into(),
                owner: ProviderOwner::Core,
                spec_version: 1,
                order: 0,
                provider: std::sync::Arc::new(FortyTwo),
            },
        )
        .expect("captcha");
    }

    fn register(&self, _app: &mut laravel::container::Registrar) {}
}

/// The test application with the captcha.
fn with_captcha() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(Captcha);
        })
        .create()
}

/// When the store guards the review form with a captcha, a review without the right answer is refused.
#[laravel::test(app = with_captcha)]
async fn the_store_captcha_guards_the_review_form(app: Application) {
    ready().await;
    setting(REQUIRE_PURCHASED, "0").await;
    for (key, value) in [
        ("captcha_mode", "1"),
        ("captcha_page", r#"["review"]"#),
        ("captcha_method", "FortyTwo"),
    ] {
        gp247_core::testing::bundled::set_config(
            &gp247_core::kernel::StoreId::root(),
            "captcha_config",
            key,
            value,
            false,
        )
        .await;
    }
    let shirt = product("shirt", "Shirt").await;
    customer("ana@example.test", "Ana").await;
    let browser = signed_in(&app, "ana@example.test").await;
    app.get(page("shirt"))
        .with_cookies_from(&browser)
        .await
        .assert_see(r#"<input name="answer" data-page="review">"#);
    app.post(SUBMIT)
        .with_cookies_from(&browser)
        .form([("product_id", shirt.as_str()), ("rating", "5"), ("answer", "41")])
        .await
        .assert_status(303);
    assert!(reviews(&shirt).await.is_empty());
    app.post(SUBMIT)
        .with_cookies_from(&browser)
        .form([("product_id", shirt.as_str()), ("rating", "5"), ("answer", "42")])
        .await
        .assert_status(303);
    assert_eq!(reviews(&shirt).await.len(), 1);
}

/// A review the shop refused waits to be looked at again once it is changed, even where reviews publish themselves.
#[laravel::test(app = create)]
async fn a_refused_review_never_publishes_itself(app: Application) {
    ready().await;
    setting("productrating_auto_approve", "1").await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let bought = order(&ana, &shirt, DONE).await;
    let id = review(&shirt, &ana, "Ana Lee", 2, 2, &bought).await;
    let browser = signed_in(&app, "ana@example.test").await;
    let save = async || {
        app.post(format!("/product-rating/review/{id}/update"))
            .with_cookies_from(&browser)
            .form([("rating", "5"), ("content", "The same again")])
            .await
            .assert_status(303);
        reviews(&shirt).await[0].2
    };
    assert_eq!(save().await, 0, "waits for the shop");
    assert_eq!(save().await, 0, "and still does when it is saved once more");
}
