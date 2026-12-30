//! Feature-Test: duplicating a product — the copy is switched off with no stock or history, gets `-copy` then
//! `-copy-N` sku and alias, each name the copy label of its language, keeps texts, categories, tags, images and
//! variants; a plugin hook runs inside the same transaction and a failing hook cancels the whole copy.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-duplicate
// @aidlc-story US-SADM-product-duplicate-plugin-hook
// @aidlc-adr ADR-shop-admin-catalog-extension-hooks

mod support;

use std::sync::Arc;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::hooks::{HookFuture, ProductDuplicateHook, catalog_hooks};
use gp247_shop::shop_admin::application::product::duplicate::duplicate;
use gp247_shop::shop_admin::domain::problems::CatalogRule;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{admin, configure, create, owner};
use support::catalog::{ROOT, category, form, id_of, product, with};

const PRODUCTS: &str = "/gp247_admin/product";

/// Plugin hook writing a marker row (or failing) while a product is duplicated.
struct ReviewsHook {
    fail: bool,
}

impl ProductDuplicateHook for ReviewsHook {
    /// Plugin key.
    fn key(&self) -> &str {
        if self.fail { "broken-reviews" } else { "reviews" }
    }

    /// Records the copy in the plugin's data, or fails.
    fn duplicate<'a>(&'a self, source: &'a str, copy: &'a str, _: &'a WriteContext) -> HookFuture<'a, ()> {
        let fail = self.fail;
        Box::pin(async move {
            let marker = format!("{source}>{copy}");
            db::query!("INSERT INTO gp247_shop_product_tag (name, alias, store_id) VALUES ({marker}, {marker}, '1')")
                .update()
                .await?;
            if fail {
                return Err(laravel::abort(500));
            }
            Ok(())
        })
    }
}

/// Provider of a plugin registering `hook`.
struct PluginProvider(bool);

impl ServiceProvider for PluginProvider {
    /// Adds the hook.
    fn config(&self, config: &mut Config, _env: &Env) {
        catalog_hooks(config).duplicator(Arc::new(ReviewsHook { fail: self.0 }));
    }

    /// Nothing to register.
    fn register(&self, _app: &mut Registrar) {}
}

/// Admin application with a working plugin hook.
fn with_hook() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(PluginProvider(false));
        })
        .create()
}

/// Admin application with a failing plugin hook.
fn with_broken_hook() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(PluginProvider(true));
        })
        .create()
}

/// A full product to copy.
async fn source(app: &Application, owner: &gp247_core::admin_shell::AdminUser) -> String {
    let shirts = category(ROOT, "shirts").await;
    let color = support::catalog::attribute_group(ROOT, "Color").await;
    app.post(PRODUCTS)
        .acting_as(owner)
        .json(with(
            form("ORIG", &shirts),
            json!({
                "alias": "orig", "image": "/a.png", "images": ["/b.png"], "tags": "Kept",
                "variants": [{ "attribute_group_id": color, "name": "Red", "slug": "red" }],
                "approve": "0", "date_available": "2026-12-24",
                "product_type": "download", "download_path": "files/manual.pdf",
                "promotion_use": "1", "promotion": { "price": "70", "date_end": "2026-12-31" },
            }),
        ))
        .await
        .assert_redirect();
    let id = id_of("ORIG").await.unwrap();
    db::query!("UPDATE gp247_shop_product SET sold = 9, view = 3, upc = '123' WHERE id = {id}")
        .update()
        .await
        .unwrap();
    id
}

/// Copy row and part counts as text.
async fn copy_summary(id: &str) -> String {
    db::query!(
        "SELECT p.sku || '|' || p.alias || '|' || p.status::text || '|' || p.stock::text || '|' || COALESCE(p.sold, 0)::text || '|'
                || COALESCE(p.upc, '') || '|' || (SELECT name FROM gp247_shop_product_description WHERE product_id = p.id AND lang = 'vi')
                || '|' || (SELECT count(*) FROM gp247_shop_product_category WHERE product_id = p.id)::text
                || (SELECT count(*) FROM gp247_shop_product_tag_pivot WHERE product_id = p.id)::text
                || (SELECT count(*) FROM gp247_shop_product_image WHERE product_id = p.id)::text
                || (SELECT count(*) FROM gp247_shop_product_attribute WHERE product_id = p.id)::text
         FROM gp247_shop_product p WHERE p.id = {id}"
    )
    .scalar::<String>()
    .await
    .unwrap()
    .unwrap()
}

/// The copy keeps the matrix, is switched off and gets `-copy`, then `-copy-2`.
#[laravel::test(app = create)]
async fn a_duplicated_product_is_switched_off_with_free_sku_and_alias(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let original = source(&app, &owner).await;

    app.post(format!("{PRODUCTS}/duplicate/{original}"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    let copy = id_of("ORIG-copy").await.expect("copy");
    assert_eq!(
        copy_summary(&copy).await,
        "ORIG-copy|orig-copy|0|0.00|0.00||Product ORIG VI (bản sao)|1111"
    );

    app.post(format!("{PRODUCTS}/duplicate/{original}"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert!(id_of("ORIG-copy-2").await.is_some());
    app.post(format!("{PRODUCTS}/duplicate/PRD-NOPE"))
        .acting_as(&owner)
        .await
        .assert_not_found();
}

/// A plugin hook writes its own data inside the copy.
#[laravel::test(app = with_hook)]
async fn a_plugin_hook_copies_its_data_with_the_product(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let original = source(&app, &owner).await;
    app.post(format!("{PRODUCTS}/duplicate/{original}"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    let copy = id_of("ORIG-copy").await.expect("copy");
    let marker = format!("{original}>{copy}");
    let written = db::query!("SELECT count(*) FROM gp247_shop_product_tag WHERE alias = {marker}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(written, Some(1));
}

/// A failing plugin hook cancels the copy and the plugin is named.
#[laravel::test(app = with_broken_hook)]
async fn a_failing_plugin_hook_cancels_the_whole_copy(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let original = source(&app, &owner).await;
    app.post(format!("{PRODUCTS}/duplicate/{original}"))
        .acting_as(&owner)
        .await
        .assert_invalid(&["id"]);
    assert!(id_of("ORIG-copy").await.is_none(), "nothing of the copy stays");
    let markers = db::query!("SELECT count(*) FROM gp247_shop_product_tag WHERE alias LIKE 'PRD-%>%'")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(markers, Some(0), "the hook's own write is rolled back too");
}

/// Every part of the copy matrix is copied: approval, day on sale, download (same file), promotion, and each name
/// gets the copy label of its own language.
#[laravel::test(app = create)]
async fn the_copy_keeps_every_part_of_the_matrix_with_labels_per_language(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let original = source(&app, &owner).await;
    app.post(format!("{PRODUCTS}/duplicate/{original}"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    let copy = id_of("ORIG-copy").await.expect("copy");
    let parts = db::query!(
        "SELECT p.approve::text || '|' || COALESCE(p.date_available::text, '') || '|' || p.product_type || '|'
                || (SELECT path FROM gp247_shop_product_download WHERE product_id = p.id) || '|'
                || (SELECT price_promotion::text FROM gp247_shop_product_promotion WHERE product_id = p.id) || '|'
                || (SELECT name FROM gp247_shop_product_description WHERE product_id = p.id AND lang = 'en') || '|'
                || (SELECT name FROM gp247_shop_product_description WHERE product_id = p.id AND lang = 'ja')
         FROM gp247_shop_product p WHERE p.id = {copy}"
    )
    .scalar::<String>()
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        parts,
        "0|2026-12-24|download|files/manual.pdf|70.00|Product ORIG (copy)|Product ORIG JA (コピー)"
    );
}

/// A combo's copy lists the same components with the same quantities.
#[laravel::test(app = create)]
async fn a_duplicated_combo_lists_the_same_components(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let part = product(ROOT, "PART", 0).await;
    app.post(PRODUCTS)
        .acting_as(&owner)
        .json(with(
            form("KIT", &shirts),
            json!({ "kind": "1", "build": [{ "product_id": part, "quantity": "3" }] }),
        ))
        .await
        .assert_redirect();
    let kit = id_of("KIT").await.unwrap();
    app.post(format!("{PRODUCTS}/duplicate/{kit}"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    let copy = id_of("KIT-copy").await.expect("copy");
    let parts = db::query!(
        "SELECT string_agg(product_id || 'x' || quantity::text, ',') FROM gp247_shop_product_build WHERE build_id = {copy}"
    )
    .scalar::<String>()
    .await
    .unwrap();
    assert_eq!(parts.as_deref(), Some("PRD-PARTx3.00"));
}

/// A product of another store is never copied through a store's context, and an administrator without the
/// permission cannot duplicate at all.
#[laravel::test(app = create)]
async fn a_product_is_duplicated_only_inside_its_store_and_with_the_permission(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let original = source(&app, &owner).await;
    let other = StoreId::parse("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B").unwrap();
    let refused = duplicate(&WriteContext::import(other), &original)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(refused[0].rule, CatalogRule::Unknown);

    let clerk = admin("clerk", None).await;
    app.post(format!("{PRODUCTS}/duplicate/{original}"))
        .acting_as(&clerk)
        .await
        .assert_forbidden();
    assert!(id_of("ORIG-copy").await.is_none());
}
