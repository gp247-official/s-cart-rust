//! Storefront routes of the shop (paths and `route()` names as in S-Cart PHP), the catalog URL builder and the
//! layout page types the front admin offers for layout blocks.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers
// @aidlc-adr ADR-storefront-interaction-endpoints
// @aidlc-unit seo
// @aidlc-story US-SEO-002
// @aidlc-adr ADR-seo-url-scheme

use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::{Locale, StoreId};
use gp247_front::front_admin::application::layout_pages::layout_pages;
use gp247_front::frontend_template_dev::application::extensions::theme_extensions;
use gp247_front::seo::application::urls::{localized_url, storefront_url};
use gp247_front::storefront::application::visitor::{recognize_visitor, recognize_visitor_always};
use laravel::config::Config;
use laravel::routing::Router;
use serde_json::{Value, json};

use super::handlers::{
    account, auth, brands, cart, categories, checkout, currency, lists, order, products, search, tags,
};
use super::middleware::{
    checkout_allowed, guests_only, limit_client, require_confirmed_address, require_customer, save_changed_cart,
};
use crate::storefront::application::catalog_read::CatalogUrls;
use crate::storefront::application::customer_auth::verification::VerificationLink;
use crate::storefront::domain::product_list::ListKind;

/// Owner of the routes and page types published here.
pub const OWNER: &str = "gp247-shop";

/// Layout page types of the screens of this bolt, with their admin labels.
const LAYOUT_PAGES: [(&str, &str); 12] = [
    ("shop_auth", "admin.layout_block_page.shop_auth"),
    ("shop_profile", "admin.layout_block_page.shop_profile"),
    ("shop_product_list", "admin.layout_block_page.shop_product_list"),
    ("shop_product_detail", "admin.layout_block_page.shop_product_detail"),
    ("shop_search", "admin.layout_block_page.shop_search"),
    ("shop_cart", "admin.layout_block_page.shop_cart"),
    ("shop_checkout", "admin.layout_block_page.shop_checkout"),
    ("shop_checkout_confirm", "admin.layout_block_page.shop_checkout_confirm"),
    ("shop_order_success", "admin.layout_block_page.shop_order_success"),
    ("shop_item_list", "admin.layout_block_page.shop_item_list"),
    ("shop_wishlist", "admin.layout_block_page.shop_wishlist"),
    ("shop_compare", "admin.layout_block_page.shop_compare"),
];

/// Cart changes one client may make per minute.
pub const CART_WRITES_PER_MINUTE: u32 = 60;
/// Registrations, reset requests and other account forms one client may send per minute (as S-Cart PHP's API).
pub const ACCOUNT_WRITES_PER_MINUTE: u32 = 5;
/// Sign-in forms one client may send per minute; guessing passwords is limited far below, by account and client.
pub const SIGN_INS_PER_MINUTE: u32 = 60;
/// Profile and address forms one client may send per minute.
pub const PROFILE_WRITES_PER_MINUTE: u32 = 30;
/// Steps of a checkout one client may answer per minute.
pub const CHECKOUT_WRITES_PER_MINUTE: u32 = 60;
/// Orders one client may place, or send to a gateway again, per minute.
pub const ORDERS_PER_MINUTE: u32 = 20;

/// Mounts the storefront routes of the shop.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn web(route: &mut Router) {
    route.middleware(recognize_visitor).group(|route| {
        route.middleware(save_changed_cart).group(|route| {
            catalog(route);
            orders(route);
        });
        customers(route);
    });
    // WHY outside: a customer who comes back from the gateway must find their order, and be able to pay it, while the store
    // is closed (ADR-storefront-maintenance-mode).
    route.middleware(recognize_visitor_always).group(placed_order);
}

/// The page of an order just placed, and paying it.
fn placed_order(route: &mut Router) {
    route.get("/order-success", order::success);
    route
        .post("/order-pay", order::pay)
        .middleware(limit_client("order", ORDERS_PER_MINUTE));
}

/// The checkout.
fn orders(route: &mut Router) {
    route.middleware(require_confirmed_address).group(|route| {
        route.middleware(checkout_allowed).group(|route| {
            route.get("/checkout", checkout::show);
            route
                .post("/checkout-prepare", checkout::prepare_checkout)
                .middleware(limit_client("checkout", CHECKOUT_WRITES_PER_MINUTE));
            route
                .post("/checkout-process", checkout::process)
                .middleware(limit_client("checkout", CHECKOUT_WRITES_PER_MINUTE));
            route.get("/checkout-confirm", checkout::confirm);
            route
                .post("/order-add", checkout::place_order)
                .middleware(limit_client("order", ORDERS_PER_MINUTE));
        });
    });
}

/// Routes of customers: signing in, registering, forgotten passwords, confirming an address, the account.
fn customers(route: &mut Router) {
    route.middleware(guests_only).group(|route| {
        route.get("/customer/login", auth::show_login);
        route
            .post("/customer/login", auth::login)
            .middleware(limit_client("customer-login", SIGN_INS_PER_MINUTE));
        route.get("/customer/register", auth::show_register);
        route
            .post("/customer/register", auth::register)
            .middleware(limit_client("customer-register", ACCOUNT_WRITES_PER_MINUTE));
        route.get("/customer/forgot", auth::show_forgot);
        route
            .post("/customer/password/email", auth::forgot)
            .middleware(limit_client("customer-forgot", ACCOUNT_WRITES_PER_MINUTE));
    });
    route.get("/customer/password/reset/{token}", auth::show_reset);
    route
        .post("/customer/password/reset", auth::reset)
        .middleware(limit_client("customer-reset", ACCOUNT_WRITES_PER_MINUTE));
    route.post("/customer/logout", auth::logout);
    route.get("/customer/email/verify/{id}/{token}", auth::verify);
    route.middleware(require_customer).group(|route| {
        route.get("/customer/email/verify", auth::show_verify);
        route
            .post("/customer/email/verify", auth::resend_verification)
            .middleware(limit_client("customer-verify", ACCOUNT_WRITES_PER_MINUTE));
        route.middleware(require_confirmed_address).group(|route| {
            route.get("/customer", account::index);
            route.get("/customer/change-infomation", account::show_profile);
            route
                .post("/customer/change_infomation", account::save_profile)
                .middleware(limit_client("customer-profile", PROFILE_WRITES_PER_MINUTE));
            route.get("/customer/change-password", account::show_password);
            route
                .post("/customer/change_password", account::save_password)
                .middleware(limit_client("customer-password", ACCOUNT_WRITES_PER_MINUTE));
            route.get("/customer/order-list", account::orders);
            route.get("/customer/order-detail/{id}", account::order_detail);
            route.get("/customer/address-list", account::addresses);
            route.get("/customer/add-address", account::new_address);
            route
                .post("/customer/add-address", account::add_address)
                .middleware(limit_client("customer-address", PROFILE_WRITES_PER_MINUTE));
            route.get("/customer/update-address/{id}", account::edit_address);
            route
                .post("/customer/update-address/{id}", account::update_address)
                .middleware(limit_client("customer-address", PROFILE_WRITES_PER_MINUTE));
            route
                .post("/customer/delete-address", account::delete_address)
                .middleware(limit_client("customer-address", PROFILE_WRITES_PER_MINUTE));
        });
    });
}

/// Catalog, cart and currency routes.
fn catalog(route: &mut Router) {
    route.get("/product", products::index);
    route.get("/product/{alias}", products::show);
    route.get("/category", categories::index);
    route.get("/category/{alias}", categories::show);
    route.get("/brand", brands::index);
    route.get("/brand/{alias}", brands::show);
    route.get("/tag/{alias}", tags::show);
    route.get("/search", search::show);
    route.get("/currency/{code}", currency::switch);
    route.get("/cart", cart::show);
    route
        .post("/cart_add", cart::add)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    route
        .post("/update_to_cart", cart::update)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    route
        .post("/cart_remove", cart::remove)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    route
        .post("/cart_clear", cart::clear)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    product_lists(route);
}

/// Wish list and comparison list pages and their actions (writes share the cart's limit).
fn product_lists(route: &mut Router) {
    route.get("/wishlist", lists::wishlist);
    route.get("/compare", lists::compare);
    route
        .post("/wishlist_add", lists::wishlist_add)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    route
        .post("/wishlist_remove", lists::wishlist_remove)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    route
        .post("/wishlist_clear", lists::wishlist_clear)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    route
        .post("/compare_add", lists::compare_add)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    route
        .post("/compare_remove", lists::compare_remove)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
    route
        .post("/compare_clear", lists::compare_clear)
        .middleware(limit_client("cart", CART_WRITES_PER_MINUTE));
}

/// Publishes the route names for templates and the layout page types; runs in the shop provider's `config` hook.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn declare(config: &mut Config) {
    theme_extensions(config)
        .route("product.all", OWNER, |_| {
            public(laravel::url::route(products::index, ()), false)
        })
        .route("product.detail", OWNER, |args| {
            public(
                laravel::url::route(products::show, args.get("alias", 0).unwrap_or_default()),
                true,
            )
        })
        .route("category.all", OWNER, |_| {
            public(laravel::url::route(categories::index, ()), false)
        })
        .route("category.detail", OWNER, |args| {
            public(
                laravel::url::route(categories::show, args.get("alias", 0).unwrap_or_default()),
                true,
            )
        })
        .route("brand.all", OWNER, |_| {
            public(laravel::url::route(brands::index, ()), false)
        })
        .route("brand.detail", OWNER, |args| {
            public(
                laravel::url::route(brands::show, args.get("alias", 0).unwrap_or_default()),
                true,
            )
        })
        .route("shop.tag", OWNER, |args| {
            public(
                laravel::url::route(tags::show, args.get("alias", 0).unwrap_or_default()),
                true,
            )
        })
        .route("front.search", OWNER, |_| {
            public(laravel::url::route(search::show, ()), true)
        })
        .route("cart", OWNER, |_| public(laravel::url::route(cart::show, ()), true))
        .route("cart.add", OWNER, |_| laravel::url::route(cart::add, ()))
        .route("cart.update", OWNER, |_| laravel::url::route(cart::update, ()))
        .route("cart.remove", OWNER, |_| laravel::url::route(cart::remove, ()))
        .route("cart.clear", OWNER, |_| laravel::url::route(cart::clear, ()))
        .route("cart.wishlist", OWNER, |_| Ok(list_url(ListKind::Wishlist)))
        .route("cart.compare", OWNER, |_| Ok(list_url(ListKind::Compare)))
        .route("cart.wishlist_add", OWNER, |_| {
            laravel::url::route(lists::wishlist_add, ())
        })
        .route("cart.wishlist_remove", OWNER, |_| {
            laravel::url::route(lists::wishlist_remove, ())
        })
        .route("cart.wishlist_clear", OWNER, |_| {
            laravel::url::route(lists::wishlist_clear, ())
        })
        .route("cart.compare_add", OWNER, |_| {
            laravel::url::route(lists::compare_add, ())
        })
        .route("cart.compare_remove", OWNER, |_| {
            laravel::url::route(lists::compare_remove, ())
        })
        .route("cart.compare_clear", OWNER, |_| {
            laravel::url::route(lists::compare_clear, ())
        })
        .route("checkout", OWNER, |_| Ok(checkout_url()))
        .route("checkout.prepare", OWNER, |_| {
            laravel::url::route(checkout::prepare_checkout, ())
        })
        .route("checkout.process", OWNER, |_| Ok(checkout_process_url()))
        .route("checkout.confirm", OWNER, |_| Ok(confirm_url()))
        .route("order.add", OWNER, |_| Ok(place_order_url()))
        .route("order.success", OWNER, |_| Ok(order_success_url()))
        .route("order.pay", OWNER, |_| Ok(order_pay_url()))
        .route("customer.order_list", OWNER, |_| Ok(orders_url()))
        .route("customer.order_detail", OWNER, |args| {
            Ok(order_url(args.get("id", 0).unwrap_or_default()))
        })
        .route("customer.login", OWNER, |_| Ok(login_url()))
        .route("customer.register", OWNER, |_| Ok(register_url()))
        .route("customer.forgot", OWNER, |_| Ok(forgot_url()))
        .route("customer.logout", OWNER, |_| laravel::url::route(auth::logout, ()))
        .route("customer.index", OWNER, |_| Ok(account_url()))
        .route("customer.change_infomation", OWNER, |_| Ok(profile_url()))
        .route("customer.change_password", OWNER, |_| Ok(password_url()))
        .route("customer.address_list", OWNER, |_| Ok(addresses_url()))
        .route("customer.add_address", OWNER, |_| Ok(new_address_url()))
        .route("front.currency", OWNER, |args| {
            laravel::url::route(currency::switch, args.get("code", 0).unwrap_or_default())
        });
    let pages = layout_pages(config);
    for (token, label) in LAYOUT_PAGES {
        pages.add(token, label, OWNER);
    }
}

/// Catalog URLs built from the shop's routes (`#` when a route is not mounted, as in a bare test application).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Debug, Clone, Copy, Default)]
pub struct RouteUrls;

impl CatalogUrls for RouteUrls {
    fn product(&self, alias: &str) -> String {
        storefront_url(&product_route_url(alias), true)
    }

    fn category(&self, alias: &str) -> String {
        storefront_url(&category_route_url(alias), true)
    }

    fn brand(&self, alias: &str) -> String {
        storefront_url(&brand_route_url(alias), true)
    }

    fn tag(&self, alias: &str) -> String {
        storefront_url(&tag_route_url(alias), true)
    }
}

/// A route URL as published (language, suffix) — the form `route()` gives templates (ADR-seo-url-scheme).
fn public(url: laravel::Result<String>, suffixed: bool) -> laravel::Result<String> {
    url.map(|url| storefront_url(&url, suffixed))
}

/// Route URL of the list of all products (no language); `None` when the route is not mounted.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub fn product_list_url() -> Option<String> {
    laravel::url::route(products::index, ()).ok()
}

/// Route URL of product `alias` (no language, no suffix; `#` when not mounted).
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn product_route_url(alias: &str) -> String {
    laravel::url::route(products::show, alias.to_string()).unwrap_or_else(|_| "#".into())
}

/// Route URL of category `alias`.
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn category_route_url(alias: &str) -> String {
    laravel::url::route(categories::show, alias.to_string()).unwrap_or_else(|_| "#".into())
}

/// Route URL of brand `alias`.
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn brand_route_url(alias: &str) -> String {
    laravel::url::route(brands::show, alias.to_string()).unwrap_or_else(|_| "#".into())
}

/// Route URL of tag `alias`.
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn tag_route_url(alias: &str) -> String {
    laravel::url::route(tags::show, alias.to_string()).unwrap_or_else(|_| "#".into())
}

/// Route URL of the search page.
pub fn search_route_url() -> String {
    laravel::url::route(search::show, ()).unwrap_or_else(|_| "#".into())
}

/// Route URL of the cart page.
pub fn cart_route_url() -> String {
    laravel::url::route(cart::show, ()).unwrap_or_else(|_| "/cart".into())
}

/// Route URL of the category list.
pub fn category_index_route_url() -> String {
    laravel::url::route(categories::index, ()).unwrap_or_else(|_| "#".into())
}

/// Route URL of the brand list.
pub fn brand_index_route_url() -> String {
    laravel::url::route(brands::index, ()).unwrap_or_else(|_| "#".into())
}

/// URL that switches the display currency to `code`.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub fn currency_url(code: &str) -> String {
    laravel::url::route(currency::switch, code).unwrap_or_else(|_| "#".into())
}

/// URL of the product listing.
pub fn product_index_url() -> String {
    storefront_url(&product_index_route_url(), false)
}

/// Route URL of the product listing.
pub fn product_index_route_url() -> String {
    laravel::url::route(products::index, ()).unwrap_or_else(|_| "#".into())
}

/// URL of the cart page.
pub fn cart_url() -> String {
    storefront_url(&cart_route_url(), true)
}

/// Route URL of the page of list `kind` (no language, no suffix).
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn list_route_url(kind: ListKind) -> String {
    let route = match kind {
        ListKind::Wishlist => laravel::url::route(lists::wishlist, ()),
        ListKind::Compare => laravel::url::route(lists::compare, ()),
    };
    route.unwrap_or_else(|_| format!("/{}", kind.key()))
}

/// Public URL of the page of list `kind`.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn list_url(kind: ListKind) -> String {
    storefront_url(&list_route_url(kind), true)
}

/// Form action adding to the cart.
pub fn cart_add_url() -> String {
    laravel::url::route(cart::add, ()).unwrap_or_else(|_| "#".into())
}

/// URL of the storefront script of the base screens (`/vendor/shop/storefront.js`).
pub fn script_url() -> String {
    laravel::url::vendor_asset("shop", "storefront.js")
}

/// Store of the current request.
pub fn store() -> StoreId {
    current_store().unwrap_or_else(StoreId::root)
}

/// `url`, or the site root when its route is not mounted.
fn or_root(url: laravel::Result<String>) -> String {
    url.unwrap_or_else(|_| "/".into())
}

/// `url` as visitors see it, with the language and suffix of the store's pages.
fn page_url(url: String) -> String {
    storefront_url(&url, true)
}

/// Home page.
pub fn home_url() -> String {
    storefront_url(
        &or_root(laravel::url::route(
            gp247_front::storefront::infrastructure::handlers::home::show,
            (),
        )),
        false,
    )
}

/// Sign-in page, without language or suffix.
pub fn login_route() -> String {
    or_root(laravel::url::route(auth::show_login, ()))
}

/// Sign-in page.
pub fn login_url() -> String {
    page_url(login_route())
}

/// Register page, without language or suffix.
pub fn register_route() -> String {
    or_root(laravel::url::route(auth::show_register, ()))
}

/// Register page.
pub fn register_url() -> String {
    page_url(register_route())
}

/// Forgotten password page, without language or suffix.
pub fn forgot_route() -> String {
    or_root(laravel::url::route(auth::show_forgot, ()))
}

/// Forgotten password page.
pub fn forgot_url() -> String {
    page_url(forgot_route())
}

/// `url` as published in the language of the page, without suffix: form targets and addresses holding a key or an id.
fn plain_url(url: laravel::Result<String>) -> String {
    storefront_url(&or_root(url), false)
}

/// Page choosing a new password with `token`.
pub fn reset_url(token: &str) -> String {
    plain_url(laravel::url::route(auth::show_reset, token.to_string()))
}

/// Page asking to confirm the address, without language or suffix.
pub fn verify_route() -> String {
    or_root(laravel::url::route(auth::show_verify, ()))
}

/// Page asking to confirm the address.
pub fn verify_url() -> String {
    page_url(verify_route())
}

/// Overview of the account, without language.
pub fn account_route() -> String {
    or_root(laravel::url::route(account::index, ()))
}

/// Overview of the account.
pub fn account_url() -> String {
    storefront_url(&account_route(), false)
}

/// Profile form, without language or suffix.
pub fn profile_route() -> String {
    or_root(laravel::url::route(account::show_profile, ()))
}

/// Profile form.
pub fn profile_url() -> String {
    page_url(profile_route())
}

/// Password form, without language or suffix.
pub fn password_route() -> String {
    or_root(laravel::url::route(account::show_password, ()))
}

/// Password form.
pub fn password_url() -> String {
    page_url(password_route())
}

/// Checkout page, without language or suffix.
pub fn checkout_route() -> String {
    or_root(laravel::url::route(checkout::show, ()))
}

/// Checkout page.
pub fn checkout_url() -> String {
    page_url(checkout_route())
}

/// Confirmation page of the checkout, without language or suffix.
pub fn confirm_route() -> String {
    or_root(laravel::url::route(checkout::confirm, ()))
}

/// Confirmation page of the checkout.
pub fn confirm_url() -> String {
    page_url(confirm_route())
}

/// Where the answers of a checkout step are sent.
pub fn checkout_process_url() -> String {
    plain_url(laravel::url::route(checkout::process, ()))
}

/// Where the confirmed order is sent.
pub fn place_order_url() -> String {
    plain_url(laravel::url::route(checkout::place_order, ()))
}

/// Page of an order just placed, without language or suffix.
pub fn order_success_route() -> String {
    or_root(laravel::url::route(order::success, ()))
}

/// Page of an order just placed.
pub fn order_success_url() -> String {
    page_url(order_success_route())
}

/// Where paying an order again is asked.
pub fn order_pay_url() -> String {
    plain_url(laravel::url::route(order::pay, ()))
}

/// Order history, without language or suffix.
pub fn orders_route() -> String {
    or_root(laravel::url::route(account::orders, ()))
}

/// Order history.
pub fn orders_url() -> String {
    page_url(orders_route())
}

/// Page of order `id` in the account, without language.
pub fn order_route(id: &str) -> String {
    or_root(laravel::url::route(account::order_detail, id.to_string()))
}

/// Page of order `id` in the account.
pub fn order_url(id: &str) -> String {
    storefront_url(&order_route(id), false)
}

/// Address book, without language or suffix.
pub fn addresses_route() -> String {
    or_root(laravel::url::route(account::addresses, ()))
}

/// Address book.
pub fn addresses_url() -> String {
    page_url(addresses_route())
}

/// Form adding an address.
pub fn new_address_url() -> String {
    page_url(or_root(laravel::url::route(account::new_address, ())))
}

/// Where the form adding an address is sent.
pub fn new_address_post_url() -> String {
    plain_url(laravel::url::route(account::add_address, ()))
}

/// Form changing address `id`, and where it is sent.
pub fn address_url(id: &str) -> String {
    plain_url(laravel::url::route(account::edit_address, id.to_string()))
}

/// Address of the form changing address `id`, without language.
pub fn address_route(id: &str) -> String {
    or_root(laravel::url::route(account::edit_address, id.to_string()))
}

/// Address of the form adding an address, without language or suffix.
pub fn new_address_route() -> String {
    or_root(laravel::url::route(account::new_address, ()))
}

/// Path and query of `url`, for a link sent outside the request.
fn path_of(url: &str) -> String {
    let after_scheme = url.find("://").map_or(0, |at| at + 3);
    url[after_scheme..]
        .find('/')
        .map_or_else(|| "/".to_string(), |at| url[after_scheme + at..].to_string())
}

/// Path of `url` in `locale`, for a message sent outside a page.
fn mailed_path(url: laravel::Result<String>, locale: &Locale) -> String {
    path_of(&localized_url(&or_root(url), Some(locale.as_str()), false))
}

/// Path of the page choosing a new password with `token`.
pub fn reset_path(token: &str, locale: &Locale) -> String {
    mailed_path(laravel::url::route(auth::show_reset, token.to_string()), locale)
}

/// Path of the account, for a message.
pub fn account_path(locale: &Locale) -> String {
    mailed_path(laravel::url::route(account::index, ()), locale)
}

/// Path of the page of order `id` in the customer's account, for a message.
pub fn order_path(id: &str, locale: &Locale) -> String {
    mailed_path(laravel::url::route(account::order_detail, id.to_string()), locale)
}

/// Path of confirmation link `link`.
pub fn verification_path(link: &VerificationLink, locale: &Locale) -> String {
    let path = mailed_path(
        laravel::url::route(auth::verify, (link.id.clone(), link.token.clone())),
        locale,
    );
    format!("{path}?expires={}&signature={}", link.expires, link.signature)
}

/// Links and form targets of the sign-in, register and password pages.
pub fn auth_urls() -> Value {
    json!({
        "login": login_url(),
        "login_post": plain_url(laravel::url::route(auth::login, ())),
        "register": register_url(),
        "register_post": plain_url(laravel::url::route(auth::register, ())),
        "forgot": forgot_url(),
        "forgot_post": plain_url(laravel::url::route(auth::forgot, ())),
        "reset_post": plain_url(laravel::url::route(auth::reset, ())),
        "verify_post": plain_url(laravel::url::route(auth::resend_verification, ())),
        "logout": plain_url(laravel::url::route(auth::logout, ())),
    })
}

/// Links and form targets of the account pages.
pub fn account_urls() -> Value {
    json!({
        "index": account_url(),
        "profile": profile_url(),
        "profile_post": plain_url(laravel::url::route(account::save_profile, ())),
        "password": password_url(),
        "password_post": plain_url(laravel::url::route(account::save_password, ())),
        "orders": orders_url(),
        "addresses": addresses_url(),
        "address_add": new_address_url(),
        "address_delete": plain_url(laravel::url::route(account::delete_address, ())),
        "logout": plain_url(laravel::url::route(auth::logout, ())),
    })
}
