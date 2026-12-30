//! Feature-Test (app level): from every page of the shipped template a shopper can search, open a category, the cart
//! and their account; a shop that has nothing yet still has a complete home page.
// @aidlc-unit storefront
// @aidlc-story US-storefront-shop-navigation
// @aidlc-story US-frontend-template-dev-styled-screens

use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::scratch_dir;
use gp247_shop::storefront::infrastructure::seed::seed_storefront;
use laravel::db;
use laravel::testing::prelude::*;

/// The application with storages of its own.
fn create_app() -> Application {
    let storage = scratch_dir("gp247-app-shop-navigation");
    app::testing::configure()
        .with_env(
            "GP247_THEME_STORAGE",
            storage.join("templates").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_PLUGIN_STORAGE",
            storage.join("plugins").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_EXTENSION_STAGING",
            storage.join(".staging").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_SEO_SITEMAP_STORAGE",
            storage.join("sitemaps").to_string_lossy().into_owned(),
        )
        .create()
}

/// Root store in English with USD, and nothing to sell.
async fn new_shop() {
    assert_test_database().await;
    seed_languages().await.expect("translations");
    seed_storefront().await.expect("storefront texts");
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ('1', 'root', 'localhost', 'en', 'USD', 1, '')
         ON CONFLICT (id) DO UPDATE SET language = 'en', currency = 'USD', template = '';
         UPDATE gp247_admin_language SET status = 0;
         INSERT INTO gp247_admin_language (name, code, status, sort)
         SELECT 'English', 'en', 1, 0 WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language WHERE code = 'en');
         UPDATE gp247_admin_language SET status = 1 WHERE code = 'en';
         DELETE FROM gp247_shop_currency WHERE code = 'USD';
         INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('US Dollar', 'USD', '$', 1, 2, 1, ',', 1, 1, 0);
         DELETE FROM gp247_admin_config WHERE key = 'product_price' AND store_id = '1';
         INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ('product_config', 'product_price', '1', 0, '1');"
    )
    .unprepared()
    .await
    .expect("shop data");
}

/// One category and one product of 5 dollars, `mug`.
async fn first_product() {
    db::query!(
        "INSERT INTO gp247_shop_category (id, alias, parent, top, status, sort, store_id)
         VALUES ('CAT-kitchen', 'kitchen', '0', 1, 1, 0, '1');
         INSERT INTO gp247_shop_category_description (category_id, lang, name) VALUES ('CAT-kitchen', 'en', 'Kitchen');
         INSERT INTO gp247_shop_product (id, sku, alias, kind, status, approve, store_id, price, stock, sort, created_at)
         VALUES ('PRD-mug', 'MUG', 'mug', 0, 1, 1, '1', 5, 10, 0, CURRENT_TIMESTAMP);
         INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
         VALUES ('PRD-mug', 'en', 'Mug', '', 'A mug', '');"
    )
    .unprepared()
    .await
    .expect("first product");
}

/// Search, categories, cart and account are one click away on every page, the error page included.
#[laravel::test(app = create_app)]
async fn every_page_leads_to_search_categories_cart_and_account(app: Application) {
    new_shop().await;
    first_product().await;
    for page in [
        "/",
        "/product",
        "/product/mug",
        "/search?keyword=mug",
        "/cart",
        "/customer/login",
        "/no-such-page",
    ] {
        app.get(page)
            .await
            .assert_see(r#"data-testid="storefront-header-search""#)
            .assert_see(r#"name="keyword""#)
            .assert_see(r#"data-testid="storefront-header-category""#)
            .assert_see("Kitchen")
            .assert_see(r#"data-testid="storefront-visitor-cart""#)
            .assert_see(r#"data-testid="storefront-visitor-login""#);
    }
}

/// The menus of the header are one group, so opening one closes the other, and every page brings the script that closes
/// them with Escape or a click elsewhere.
#[laravel::test(app = create_app)]
async fn every_page_opens_one_menu_of_the_header_at_a_time(app: Application) {
    new_shop().await;
    first_product().await;
    db::query!(
        "INSERT INTO gp247_shop_category (id, alias, parent, top, status, sort, store_id)
         VALUES ('CAT-mugs', 'mugs', 'CAT-kitchen', 0, 1, 0, '1');
         INSERT INTO gp247_shop_category_description (category_id, lang, name) VALUES ('CAT-mugs', 'en', 'Mugs');
         INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         SELECT 'Yen', 'JPY', '¥', 150, 0, 1, ',', 1, 0, 1 WHERE NOT EXISTS (SELECT 1 FROM gp247_shop_currency WHERE code = 'JPY');
         UPDATE gp247_shop_currency SET status = 1 WHERE code = 'JPY'"
    )
    .unprepared()
    .await
    .expect("a sub-category and a second currency");
    for page in ["/", "/product", "/cart", "/customer/login", "/no-such-page"] {
        let html = app.get(page).await.text();
        let menus: Vec<&str> = html
            .split("<details")
            .skip(1)
            .filter_map(|menu| menu.split('>').next())
            .filter(|menu| menu.contains("data-gp247-menu"))
            .collect();
        assert_eq!(menus.len(), 2, "currency and one category on {page}: {menus:?}");
        assert!(
            menus.iter().all(|menu| menu.contains(r#"name="gpf-menu""#)),
            "{page}: {menus:?}"
        );
        assert!(html.contains("/vendor/front/theme/gp247-menus.js?id="), "{page}");
    }
    app.get("/vendor/front/theme/gp247-menus.js")
        .await
        .assert_ok()
        .assert_see("data-gp247-menu");
}

/// The search box of the header keeps what the shopper searched for.
#[laravel::test(app = create_app)]
async fn the_header_keeps_the_words_searched_for(app: Application) {
    new_shop().await;
    first_product().await;
    app.get("/search?keyword=mug")
        .await
        .assert_ok()
        .assert_see(r#"value="mug""#);
}

/// A shop without categories and products says that products are coming, and shows no empty frame.
#[laravel::test(app = create_app)]
async fn a_shop_with_nothing_to_sell_has_a_complete_home_page(app: Application) {
    new_shop().await;
    app.get("/")
        .await
        .assert_ok()
        .assert_see(r#"data-testid="gp247front-home-empty""#)
        .assert_see("New products are on the way.")
        .assert_dont_see(r#"data-testid="storefront-header-category""#)
        .assert_dont_see(r#"data-testid="storefront-home-new-products""#);
    first_product().await;
    app.get("/product/mug").await.assert_ok();
}

/// Shoppers narrow a list down to one brand, and take the brand off again, with plain links.
#[laravel::test(app = create_app)]
async fn a_list_is_narrowed_down_by_brand_with_links(app: Application) {
    new_shop().await;
    first_product().await;
    db::query!(
        "INSERT INTO gp247_shop_brand (id, name, alias, image, url, status, sort)
         VALUES ('BRD-acme', 'Acme', 'acme', '', '', 1, 0), ('BRD-other', 'Other', 'other', '', '', 1, 1);
         UPDATE gp247_shop_product SET brand_id = 'BRD-acme' WHERE id = 'PRD-mug';"
    )
    .unprepared()
    .await
    .expect("brands");
    let body = app.get("/product?filter_sort=name_asc").await.assert_ok().text();
    let links: Vec<&str> = body
        .split("<a ")
        .filter(|tag| tag.contains(r#"data-testid="storefront-product-list-brand""#))
        .collect();
    assert_eq!(links.len(), 2, "one link for each brand");
    assert!(
        links[0].contains("brand=acme")
            && links[0].contains("filter_sort=name_asc")
            && !links[0].contains("aria-current"),
        "{}",
        links[0]
    );
    let body = app
        .get("/product?brand=acme")
        .await
        .assert_ok()
        .assert_see("Mug")
        .text();
    let chosen = body
        .split("<a ")
        .find(|tag| tag.contains(r#"data-testid="storefront-product-list-brand""#))
        .expect("brand link");
    assert!(
        chosen.contains(r#"aria-current="true""#) && !chosen.contains("brand=acme"),
        "{chosen}"
    );
    app.get("/product?brand=other")
        .await
        .assert_ok()
        .assert_dont_see(">Mug<");
}

/// The price filter offers two boxes and keeps the single one that works without a script.
#[laravel::test(app = create_app)]
async fn prices_are_filtered_from_and_to(app: Application) {
    new_shop().await;
    first_product().await;
    app.get("/product?price=2__9")
        .await
        .assert_ok()
        .assert_see(r#"name="price" value="2__9""#)
        .assert_see("data-gp247-price-min")
        .assert_see("data-gp247-price-max")
        .assert_see("Mug");
    app.get("/product?price=6__9")
        .await
        .assert_ok()
        .assert_dont_see(">Mug<");
}

#[laravel::test(app = create_app)]
async fn language_and_currency_are_menus_that_name_what_is_in_use(app: Application) {
    new_shop().await;
    let one = app.get("/").await.assert_ok().text();
    assert!(
        !one.contains("gp247front-language") && !one.contains("gp247front-currency"),
        "a shop with one language and one currency offers no choice"
    );
    db::query!(
        "UPDATE gp247_admin_language SET status = 1 WHERE code = 'vi';
         DELETE FROM gp247_shop_currency WHERE code = 'VND';
         INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('VietNam Dong', 'VND', '₫', 25000, 0, 0, ',', 1, 0, 1);"
    )
    .unprepared()
    .await
    .expect("second language and currency");
    laravel::cache::flush().await.expect("fresh lists");

    let page = app.get("/").await.assert_ok().text();

    let menu = |mark: &str| {
        let start = page
            .find(&format!(r#"data-testid="{mark}""#))
            .unwrap_or_else(|| panic!("{mark} is missing"));
        page[start..].split("</details>").next().unwrap_or_default().to_string()
    };
    for (mark, chosen, other) in [
        ("gp247front-language", "English", "/locale/vi"),
        ("gp247front-currency", "USD", "/currency/VND"),
    ] {
        let menu = menu(mark);
        let (closed, open) = menu.split_once("</summary>").expect("a menu opens from its summary");
        assert!(closed.contains(chosen) && !closed.contains(other), "{closed}");
        assert!(
            open.contains(other) && open.contains(r#"aria-current="true""#),
            "{open}"
        );
    }
}

#[laravel::test(app = create_app)]
async fn a_category_with_sub_categories_opens_them_and_still_leads_to_itself(app: Application) {
    new_shop().await;
    first_product().await;
    let plain = app.get("/").await.assert_ok().text();
    assert!(
        !plain.contains("gp247front-category-menu"),
        "a category without sub-categories is a plain link"
    );
    db::query!(
        "INSERT INTO gp247_shop_category (id, alias, parent, top, status, sort, store_id)
         VALUES ('CAT-cups', 'cups', 'CAT-kitchen', 0, 1, 0, '1'), ('CAT-tea', 'tea-cups', 'CAT-cups', 0, 1, 0, '1');
         INSERT INTO gp247_shop_category_description (category_id, lang, name)
         VALUES ('CAT-cups', 'en', 'Cups'), ('CAT-tea', 'en', 'Tea cups');"
    )
    .unprepared()
    .await
    .expect("sub-categories");
    laravel::cache::flush().await.expect("fresh menu");

    let page = app.get("/").await.assert_ok().text();

    let start = page
        .find("gp247front-category-menu")
        .expect("the category opens a menu");
    let menu = page[start..].split("</details>").next().unwrap_or_default();
    let (closed, open) = menu.split_once("</summary>").expect("a menu opens from its summary");
    assert!(closed.contains("Kitchen"), "{closed}");
    for (name, address) in [("Kitchen", "kitchen"), ("Cups", "cups"), ("Tea cups", "tea-cups")] {
        assert!(open.contains(&format!(">{name}</a>")), "{name}: {open}");
        assert!(open.contains(&format!("/{address}.html")), "{address}: {open}");
    }
}
