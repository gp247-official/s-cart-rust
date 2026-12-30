//! Seeds what the order screens need and S-Cart PHP seeds at install (`DataShopInitializeSeeder`): the order, payment
//! and shipping statuses the shop relies on (ids fixed, English names) and the labels the Rust order screens add. Only
//! missing rows are added; names an administrator changed survive every run.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-payment-status-enum-alignment
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use laravel::db;

/// Labels of the Rust order screens, one `[key, text, position, locale]` row each.
const ORDER_TRANSLATIONS: &str = include_str!("../../../resources/seed/shop_admin_order_languages.json");

/// Order statuses (S-Cart PHP ids and names).
pub const ORDER_STATUSES: [(i32, &str); 7] = [
    (1, "New"),
    (2, "Processing"),
    (3, "Hold"),
    (4, "Canceled"),
    (5, "Done"),
    (6, "Failed"),
    (7, "Refunded"),
];
/// Payment statuses.
pub const PAYMENT_STATUSES: [(i32, &str); 4] = [(1, "Unpaid"), (2, "Partial payment"), (3, "Paid"), (4, "Refund")];
/// Shipping statuses.
pub const SHIPPING_STATUSES: [(i32, &str); 4] =
    [(1, "Not sent"), (2, "Sending"), (3, "Shipping done"), (4, "Refunded")];

/// Rows added by one run: statuses, labels.
///
/// # Errors
///
/// Invalid embedded seed; database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-payment-status-enum-alignment
pub async fn seed_orders() -> laravel::Result<(u64, u64)> {
    Ok((seed_order_statuses().await?, seed_order_labels().await?))
}

/// Adds the missing order, payment and shipping statuses and returns how many were added. Only for a new site: an
/// administrator can delete statuses, and running this at every update would bring them back.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-payment-status-enum-alignment
pub async fn seed_order_statuses() -> laravel::Result<u64> {
    let order = rows_json(&ORDER_STATUSES)?;
    let payment = rows_json(&PAYMENT_STATUSES)?;
    let shipping = rows_json(&SHIPPING_STATUSES)?;
    let mut statuses = db::query!(
        "INSERT INTO gp247_shop_order_status (id, name, created_at, updated_at)
         SELECT id, name, now(), now() FROM jsonb_to_recordset(CAST({order} AS jsonb)) AS x(id integer, name varchar)
         ON CONFLICT (id) DO NOTHING"
    )
    .update()
    .await?;
    statuses += db::query!(
        "INSERT INTO gp247_shop_payment_status (id, name, created_at, updated_at)
         SELECT id, name, now(), now() FROM jsonb_to_recordset(CAST({payment} AS jsonb)) AS x(id integer, name varchar)
         ON CONFLICT (id) DO NOTHING"
    )
    .update()
    .await?;
    statuses += db::query!(
        "INSERT INTO gp247_shop_shipping_status (id, name, created_at, updated_at)
         SELECT id, name, now(), now() FROM jsonb_to_recordset(CAST({shipping} AS jsonb)) AS x(id integer, name varchar)
         ON CONFLICT (id) DO NOTHING"
    )
    .update()
    .await?;
    // WHY: ids were given explicitly, so the serial sequences still point at 1; ids an administrator adds must start
    // after the business ids.
    db::query!(
        "SELECT setval(pg_get_serial_sequence('gp247_shop_order_status', 'id'), (SELECT COALESCE(max(id), 1) FROM gp247_shop_order_status)),
                setval(pg_get_serial_sequence('gp247_shop_payment_status', 'id'), (SELECT COALESCE(max(id), 1) FROM gp247_shop_payment_status)),
                setval(pg_get_serial_sequence('gp247_shop_shipping_status', 'id'), (SELECT COALESCE(max(id), 1) FROM gp247_shop_shipping_status))"
    )
    .update()
    .await?;
    Ok(statuses)
}

/// Adds the missing labels of the order screens and returns how many were added.
///
/// # Errors
///
/// Invalid embedded seed; database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-payment-status-enum-alignment
pub async fn seed_order_labels() -> laravel::Result<u64> {
    let labels: Vec<(String, String, String, String)> = serde_json::from_str(ORDER_TRANSLATIONS)?;
    let rows: Vec<serde_json::Value> = labels
        .iter()
        .map(|(code, text, position, location)| {
            serde_json::json!({"code": code, "text": text, "position": position, "location": location})
        })
        .collect();
    let payload = serde_json::to_string(&rows)?;
    let translations = db::query!(
        "INSERT INTO gp247_languages (code, text, position, location)
         SELECT code, text, position, location
         FROM jsonb_to_recordset(CAST({payload} AS jsonb))
              AS x(code varchar, text text, position varchar, location varchar)
         ON CONFLICT (code, location) DO NOTHING"
    )
    .update()
    .await?;
    if translations > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    Ok(translations)
}

/// The rows of a status table as a JSON array for `jsonb_to_recordset`.
fn rows_json(rows: &[(i32, &str)]) -> laravel::Result<String> {
    Ok(serde_json::to_string(
        &rows
            .iter()
            .map(|(id, name)| serde_json::json!({"id": id, "name": name}))
            .collect::<Vec<_>>(),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_order_label_has_an_english_and_a_vietnamese_text() {
        let labels: Vec<(String, String, String, String)> = serde_json::from_str(ORDER_TRANSLATIONS).unwrap();
        for locale in ["en", "vi"] {
            let keys: Vec<&str> = labels.iter().filter(|l| l.3 == locale).map(|l| l.0.as_str()).collect();
            let english: Vec<&str> = labels.iter().filter(|l| l.3 == "en").map(|l| l.0.as_str()).collect();
            assert_eq!(keys, english, "{locale}");
        }
        // The sales report and the notices are about orders too: their labels are planted with those of the order screens.
        let known = |code: &str| {
            ["admin.order.", "admin.report.", "admin.notice."]
                .iter()
                .any(|group| code.starts_with(group))
        };
        assert!(labels.iter().all(|l| known(&l.0) && !l.1.is_empty()));
    }

    #[test]
    fn seeded_statuses_match_the_ids_the_logic_uses() {
        use crate::shop_admin::domain::order::status::{BUSINESS_ORDER_STATUSES, payment, shipping};
        assert_eq!(ORDER_STATUSES.map(|s| s.0), BUSINESS_ORDER_STATUSES);
        assert_eq!(PAYMENT_STATUSES.map(|s| s.0), payment::BUSINESS);
        assert_eq!(SHIPPING_STATUSES.map(|s| s.0), shipping::BUSINESS);
    }
}
