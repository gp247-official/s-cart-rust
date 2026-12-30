//! Seeds the labels of the shipping Unit — the texts S-Cart PHP ships (vi, en, ja) plus the few the Rust edition adds
//! — only missing rows; texts the owner changed survive every run.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-origin-config
// @aidlc-story US-shop-shipping-shipment-lifecycle

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::db;
use serde_json::json;

/// Labels `[code, text, position, location]`.
const SHOP_SHIPPING_TRANSLATIONS: &str = include_str!("../../../resources/seed/shop_shipping_languages.json");

/// Inserts the missing labels; returns how many were added.
///
/// # Errors
///
/// A broken bundled label file; database, container or cache failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
pub async fn seed_shop_shipping() -> laravel::Result<u64> {
    let rows: Vec<(String, String, String, String)> = serde_json::from_str(SHOP_SHIPPING_TRANSLATIONS)?;
    let objects: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(code, text, position, location)| json!({ "code": code, "text": text, "position": position, "location": location }))
        .collect();
    let payload = serde_json::to_string(&objects)?;
    let added = db::query!(
        "INSERT INTO gp247_languages (code, text, position, location)
         SELECT code, text, position, location
         FROM jsonb_to_recordset(CAST({payload} AS jsonb))
              AS x(code varchar, text text, position varchar, location varchar)
         ON CONFLICT (code, location) DO NOTHING"
    )
    .update()
    .await?;
    if added > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    Ok(added)
}

/// `gp247:seed-shop-shipping` — adds the missing shipping labels.
///
/// # Errors
///
/// Console or database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
#[command("gp247:seed-shop-shipping")]
pub async fn seed_shop_shipping_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-shop-shipping", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts missing rows, never updates or deletes.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let added = seed_shop_shipping().await?;
        Ok(report.success(console, json!({ "translations": added }), |console| {
            console.info(format!("Added {added} shipping label(s)."));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_has_vietnamese_english_and_japanese() {
        let rows: Vec<(String, String, String, String)> = serde_json::from_str(SHOP_SHIPPING_TRANSLATIONS).unwrap();
        let codes: std::collections::BTreeSet<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        for code in codes {
            for locale in ["vi", "en", "ja"] {
                assert!(rows.iter().any(|r| r.0 == code && r.3 == locale), "{code} {locale}");
            }
        }
    }
}
