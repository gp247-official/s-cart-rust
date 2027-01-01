//! Reading routes of the shop's records in REST API v2: what visitors see, and what administrators work with.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-adr ADR-compat-foundation-api-route-seam
// @aidlc-adr ADR-compat-foundation-api-resource-contract

pub mod address;
pub mod gates;
pub mod guard;
pub mod member;
pub mod told;

use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::api::reading::{Matches, Reader, Record, contains};
use gp247_core::compat_foundation::application::api::resource::Resource;
use gp247_core::compat_foundation::infrastructure::api::gates::api_account_limit;
use gp247_core::compat_foundation::infrastructure::api::handlers::account;
use gp247_core::compat_foundation::infrastructure::api::handlers::reading::{Readable, read};
use gp247_core::compat_foundation::infrastructure::api::mount_api;
use gp247_core::rbac::domain::api_access::ApiRouteAccess;
use laravel::container::Registrar;
use laravel::db::{self, col};
use laravel::validation::InvalidInput;

use self::guard::CustomerApiGuard;

use self::gates::{confirmed_address, store_open};
use crate::compat_foundation::application::api::resources::{BRAND, CATEGORY, CUSTOMER, ORDER, PRODUCT, SUPPLIER};
use crate::compat_foundation::application::api::{orders, products};

/// Products.
pub struct Products;

impl Readable for Products {
    const RESOURCE: &'static Resource = &PRODUCT;

    async fn rows(reader: &Reader) -> laravel::Result<db::Builder> {
        products::rows(reader).await
    }

    async fn search(reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
        products::search(reader, rows, term).await
    }

    async fn complete(reader: &Reader, records: &mut [Record]) -> laravel::Result<()> {
        products::complete(reader, records).await
    }
}

/// Categories, found by name in any language.
pub struct Categories;

impl Readable for Categories {
    const RESOURCE: &'static Resource = &CATEGORY;

    async fn search(_reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
        let named = db::table("gp247_shop_category_description")
            .select(["category_id"])
            .filter(contains("name", term));
        Ok(rows.filter(col("id").is_in(named)).into())
    }
}

/// Brands, found by name.
pub struct Brands;

impl Readable for Brands {
    const RESOURCE: &'static Resource = &BRAND;

    async fn search(_reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
        Ok(rows.filter(contains("name", term)).into())
    }
}

/// Suppliers, found by name or email.
pub struct Suppliers;

impl Readable for Suppliers {
    const RESOURCE: &'static Resource = &SUPPLIER;

    async fn search(_reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
        Ok(rows.filter(contains("name", term) | contains("email", term)).into())
    }
}

/// Customers, found by email, phone or name.
pub struct Customers;

impl Readable for Customers {
    const RESOURCE: &'static Resource = &CUSTOMER;

    async fn search(_reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
        let found = contains("email", term)
            | contains("phone", term)
            | contains("first_name", term)
            | contains("last_name", term);
        Ok(rows.filter(found).into())
    }
}

/// Orders, found by number, email or phone.
pub struct Orders;

impl Readable for Orders {
    const RESOURCE: &'static Resource = &ORDER;

    async fn search(_reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
        let found = col("id").eq(term) | contains("email", term) | contains("phone", term);
        Ok(rows.filter(found).into())
    }

    async fn complete(reader: &Reader, records: &mut [Record]) -> laravel::Result<()> {
        orders::complete(reader, records).await
    }
}

/// The orders of the customer who reads.
pub struct MyOrders;

impl Readable for MyOrders {
    const RESOURCE: &'static Resource = &ORDER;

    async fn rows(reader: &Reader) -> laravel::Result<db::Builder> {
        let customer = reader
            .customer
            .as_deref()
            .ok_or_else(|| ApiFailure::UNAUTHENTICATED.into_error())?;
        Ok(db::table(ORDER.table).filter(col("customer_id").eq(customer)))
    }

    async fn search(_reader: &Reader, _rows: db::Builder, _term: &str) -> laravel::Result<Matches> {
        let mut invalid = InvalidInput::new();
        invalid.add("q", "This list cannot be searched.");
        Err(invalid.into())
    }

    async fn complete(reader: &Reader, records: &mut [Record]) -> laravel::Result<()> {
        orders::complete(reader, records).await
    }
}

/// Mounts the routes.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-package-route-registration
pub fn register(app: &mut Registrar) {
    mount_api(app, |api| {
        api.public(|route| {
            read::<Products, false>(route, "product");
            read::<Categories, false>(route, "category");
            read::<Brands, false>(route, "brand");
        });
        api.front(|route| {
            route.post("/login", member::login).middleware(store_open);
            route.post("/refresh", member::refresh);
            route.middleware(api_account_limit).group(|route| {
                route.post("/register", member::register).middleware(store_open);
                route.post("/password/forgot", member::forgot);
                route.post("/password/reset", member::reset);
            });
        });
        api.customer::<CustomerApiGuard>(|route| {
            route.post("/logout", account::logout);
            route.get("/info", member::info);
            route.get("/member/sessions", account::list_sessions);
            route.delete("/member/sessions/{id}", account::revoke_session);
            route.get("/member/profile", member::show_profile);
            route
                .post("/member/email/verify", member::resend_verification)
                .middleware(api_account_limit);
            route.middleware(confirmed_address).group(|route| {
                route.put("/member/profile", member::update_profile);
                route.put("/member/password", member::change_password);
                route.get("/member/address/list", address::index);
                route.post("/member/address", address::store);
                route.put("/member/address/{id}", address::update);
                route.delete("/member/address/{id}", address::destroy);
                read::<MyOrders, false>(route, "member/order");
            });
        });
        api.admin(ApiRouteAccess::read("product"), |route| {
            read::<Products, true>(route, "product")
        });
        api.admin(ApiRouteAccess::read("category"), |route| {
            read::<Categories, true>(route, "category")
        });
        api.admin(ApiRouteAccess::read("brand"), |route| {
            read::<Brands, true>(route, "brand")
        });
        api.admin(ApiRouteAccess::read("supplier"), |route| {
            read::<Suppliers, true>(route, "supplier")
        });
        api.admin(ApiRouteAccess::read("customer"), |route| {
            read::<Customers, true>(route, "customer")
        });
        api.admin(ApiRouteAccess::read("order"), |route| {
            read::<Orders, true>(route, "order")
        });
    });
}
