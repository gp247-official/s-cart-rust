//! The status lists of orders (S-Cart PHP `OrderStatusManager`, ADR-shop-admin-order-lifecycle-guards decision 5):
//! an administrator renames statuses and adds order statuses; the ids the shop relies on are never deleted, nor a status
//! an order still uses.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-payment-status-enum-alignment
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

use laravel::db;

use super::queries::StatusTable;
use crate::shop_admin::domain::order::status::{BUSINESS_ORDER_STATUSES, payment, shipping};

/// Longest status name.
pub const NAME_MAX: usize = 255;

/// Why a status change was refused.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogRefusal {
    /// Empty or too long name.
    Name,
    /// An id the shop relies on.
    Business,
    /// An order uses it.
    InUse,
    /// Not in the list.
    Unknown,
}

impl CatalogRefusal {
    /// Translation key.
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "admin.catalog.rule.required",
            Self::Business => "admin.order.status_protected",
            Self::InUse => "admin.order.status_in_use",
            Self::Unknown => "admin.order.status_invalid",
        }
    }
}

/// Ids of `table` the shop relies on.
pub fn business_ids(table: StatusTable) -> &'static [i32] {
    match table {
        StatusTable::Order => &BUSINESS_ORDER_STATUSES,
        StatusTable::Payment => &payment::BUSINESS,
        StatusTable::Shipping => &shipping::BUSINESS,
    }
}

/// Checks a name.
fn clean(name: &str) -> Result<String, CatalogRefusal> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX {
        Err(CatalogRefusal::Name)
    } else {
        Ok(name.to_string())
    }
}

/// Renames status `id` of `table`.
///
/// # Errors
///
/// Outer: database failures. Inner: the refusal.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn rename(table: StatusTable, id: i32, name: &str) -> laravel::Result<Result<(), CatalogRefusal>> {
    let name = match clean(name) {
        Ok(name) => name,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let updated = match table {
        StatusTable::Order => {
            db::query!("UPDATE gp247_shop_order_status SET name = {name}, updated_at = now() WHERE id = {id}")
                .update()
                .await?
        }
        StatusTable::Payment => {
            db::query!("UPDATE gp247_shop_payment_status SET name = {name}, updated_at = now() WHERE id = {id}")
                .update()
                .await?
        }
        StatusTable::Shipping => {
            db::query!("UPDATE gp247_shop_shipping_status SET name = {name}, updated_at = now() WHERE id = {id}")
                .update()
                .await?
        }
    };
    Ok(if updated == 0 {
        Err(CatalogRefusal::Unknown)
    } else {
        Ok(())
    })
}

/// Adds a status to `table`; returns its id.
///
/// # Errors
///
/// Outer: database failures. Inner: the refusal.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn add(table: StatusTable, name: &str) -> laravel::Result<Result<i32, CatalogRefusal>> {
    let name = match clean(name) {
        Ok(name) => name,
        Err(refusal) => return Ok(Err(refusal)),
    };
    // WHY a transaction: on its own, the insert is sent again when the connection is lost, and no unique name would stop
    // a second row.
    let id = db::transaction(async |_| match table {
        StatusTable::Order => {
            db::query!(
                "INSERT INTO gp247_shop_order_status (name, created_at, updated_at) VALUES ({name}, now(), now()) RETURNING id"
            )
            .scalar::<i32>()
            .await
        }
        StatusTable::Payment => {
            db::query!(
                "INSERT INTO gp247_shop_payment_status (name, created_at, updated_at) VALUES ({name}, now(), now()) RETURNING id"
            )
            .scalar::<i32>()
            .await
        }
        StatusTable::Shipping => {
            db::query!(
                "INSERT INTO gp247_shop_shipping_status (name, created_at, updated_at) VALUES ({name}, now(), now()) RETURNING id"
            )
            .scalar::<i32>()
            .await
        }
    })
    .await?;
    Ok(id.ok_or(CatalogRefusal::Unknown))
}

/// Deletes status `id` of `table` unless the shop relies on it or an order uses it.
///
/// # Errors
///
/// Outer: database failures. Inner: the refusal.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn delete(table: StatusTable, id: i32) -> laravel::Result<Result<(), CatalogRefusal>> {
    if business_ids(table).contains(&id) {
        return Ok(Err(CatalogRefusal::Business));
    }
    db::transaction(async |tx| {
        // WHY the lock first: an order taking this status keeps the row (`FOR KEY SHARE`) until its transaction ends.
        let held = match table {
            StatusTable::Order => {
                db::query!(tx, "SELECT 1 FROM gp247_shop_order_status WHERE id = {id} FOR UPDATE")
                    .scalar::<i32>()
                    .await?
            }
            StatusTable::Payment => {
                db::query!(tx, "SELECT 1 FROM gp247_shop_payment_status WHERE id = {id} FOR UPDATE")
                    .scalar::<i32>()
                    .await?
            }
            StatusTable::Shipping => {
                db::query!(
                    tx,
                    "SELECT 1 FROM gp247_shop_shipping_status WHERE id = {id} FOR UPDATE"
                )
                .scalar::<i32>()
                .await?
            }
        };
        if held.is_none() {
            return Ok(Err(CatalogRefusal::Unknown));
        }
        let used = match table {
            StatusTable::Order => {
                db::query!(tx, "SELECT 1 FROM gp247_shop_order WHERE status = {id} LIMIT 1")
                    .scalar::<i32>()
                    .await?
            }
            StatusTable::Payment => {
                db::query!(tx, "SELECT 1 FROM gp247_shop_order WHERE payment_status = {id} LIMIT 1")
                    .scalar::<i32>()
                    .await?
            }
            StatusTable::Shipping => {
                db::query!(
                    tx,
                    "SELECT 1 FROM gp247_shop_order WHERE shipping_status = {id} LIMIT 1"
                )
                .scalar::<i32>()
                .await?
            }
        };
        if used.is_some() {
            return Ok(Err(CatalogRefusal::InUse));
        }
        match table {
            StatusTable::Order => {
                db::query!(tx, "DELETE FROM gp247_shop_order_status WHERE id = {id}")
                    .delete()
                    .await?
            }
            StatusTable::Payment => {
                db::query!(tx, "DELETE FROM gp247_shop_payment_status WHERE id = {id}")
                    .delete()
                    .await?
            }
            StatusTable::Shipping => {
                db::query!(tx, "DELETE FROM gp247_shop_shipping_status WHERE id = {id}")
                    .delete()
                    .await?
            }
        };
        Ok(Ok(()))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_required_and_bounded() {
        assert_eq!(clean("  Shipped "), Ok("Shipped".into()));
        assert_eq!(clean(" "), Err(CatalogRefusal::Name));
        assert_eq!(clean(&"x".repeat(256)), Err(CatalogRefusal::Name));
        assert_eq!(business_ids(StatusTable::Payment), &[1, 2, 3, 4]);
        for refusal in [
            CatalogRefusal::Name,
            CatalogRefusal::Business,
            CatalogRefusal::InUse,
            CatalogRefusal::Unknown,
        ] {
            assert!(!refusal.key().is_empty());
        }
    }
}
