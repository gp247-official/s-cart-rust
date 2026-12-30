//! Adds the index the order list of the admin area reads its newest orders from; without it every visit sorts all orders
//! of the shop (NFR-SCAL-large-catalog).
//!
//! Only adds an index: no row is changed or removed, and the version before works with it. Built while orders keep coming
//! in, so it has no transaction and can be run again after it was interrupted. Down: drop it. Forward-only like the schema
//! migrations.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-shop-admin-order-screen-composition

use laravel::db::Connection;

/// Creates the index.
pub async fn migrate(db: &Connection) -> laravel::Result<()> {
    gp247_core::schema::add_index(
        db,
        "gp247_shop_order_created_at_index",
        "gp247_shop_order",
        r#""created_at" DESC, "id""#,
    )
    .await
}
