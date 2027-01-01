//! Minimal test application for gp247-shop Feature-Tests: guarded test database, core, front and shop providers
//! (the shop builds on the front: storefront rendering and SEO), with a sitemap storage of its own.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres

#![allow(dead_code)]

pub mod address;
pub mod admin;
pub mod buyer;
pub mod catalog;
pub mod checkout;
pub mod customer;
pub mod erp;
pub mod external;
pub mod log;
pub mod order;
pub mod payment;
pub mod payment_service;
pub mod queries;
pub mod shipping;
pub mod silent_service;
pub mod storefront;

use std::time::{SystemTime, UNIX_EPOCH};

use gp247_core::CoreServiceProvider;
use gp247_front::FrontServiceProvider;
use gp247_shop::ShopServiceProvider;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;

/// A sitemap directory no earlier run created, outside the repository (catalog writes rebuild the sitemap).
pub fn sitemap_storage() -> String {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    std::env::temp_dir()
        .join("gp247-shop-sitemaps")
        .join(format!("{}-{started}", std::process::id()))
        .to_string_lossy()
        .into_owned()
}

/// Builds the test application with the core, front and shop providers on the guarded test database.
pub fn configure() -> ApplicationBuilder {
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(FrontServiceProvider);
            providers.add(ShopServiceProvider);
        })
        .with_env("GP247_SEO_SITEMAP_STORAGE", sitemap_storage());
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// Creates one isolated application per test.
pub fn create() -> Application {
    configure().create()
}
