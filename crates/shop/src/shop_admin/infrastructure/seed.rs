//! Seeds what the catalog screens need and S-Cart PHP seeds at install: the product switches of the shop
//! configuration (ADR-shop-admin-product-field-gates decision 5) and the labels the Rust screens add. Only missing
//! rows are added, so values the owner changed survive every run.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-story US-SADM-product-tag-config
// @aidlc-adr ADR-shop-admin-product-field-gates

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::kernel::StoreId;
use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::db;
use serde::Serialize;
use serde_json::json;

use crate::shop_admin::domain::field_gates::CONFIG_SEED;
use crate::shop_admin::domain::shop_settings::{global_required_seed, global_seed, store_seed};

/// Labels of the Rust catalog screens, one `[key, text, position, locale]` row each.
const SHOP_ADMIN_TRANSLATIONS: &str = include_str!("../../../resources/seed/shop_admin_languages.json");

/// A configuration row as inserted.
#[derive(Serialize)]
struct ConfigRow<'a> {
    code: &'a str,
    key: &'a str,
    value: &'a str,
    sort: i32,
    detail: &'a str,
}

/// A translation row as inserted.
#[derive(Serialize)]
struct TranslationRow<'a> {
    code: &'a str,
    text: &'a str,
    position: &'a str,
    location: &'a str,
}

/// Rows added by one run.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-field-config-scope
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SeedReport {
    /// Configuration rows added.
    pub config: u64,
    /// Translation rows added.
    pub translations: u64,
    /// Order, payment and shipping status rows added (bolt B8b).
    pub statuses: u64,
}

/// Adds the missing catalog switches (store GLOBAL) and labels; never changes an existing row.
///
/// # Errors
///
/// Invalid embedded seed; database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-field-config-scope
pub async fn seed_shop_admin() -> laravel::Result<SeedReport> {
    let report = seed_settings_and_labels().await?;
    Ok(SeedReport {
        statuses: super::seed_order::seed_order_statuses().await?,
        ..report
    })
}

/// Adds the missing settings and labels of the catalog, customer, configuration and order screens, without the order
/// statuses; an update runs it, so it never brings back something an administrator can delete.
///
/// # Errors
///
/// Invalid embedded seed; database or cache failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-field-config-scope
pub async fn seed_settings_and_labels() -> laravel::Result<SeedReport> {
    let settings = global_seed();
    let required = global_required_seed();
    let rows: Vec<ConfigRow<'_>> = CONFIG_SEED
        .iter()
        .chain(settings.iter())
        .map(|(code, key, value, sort, detail)| ConfigRow {
            code,
            key,
            value,
            sort: *sort,
            detail,
        })
        .chain(required.iter().map(|(key, value)| ConfigRow {
            code: "customer_config_attribute_required",
            key,
            value,
            sort: 0,
            detail: "",
        }))
        .collect();
    let payload = serde_json::to_string(&rows)?;
    let global = StoreId::global();
    let global = global.as_str();
    let store_rows = seed_store_settings().await?;
    let config = store_rows
        + db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id, sort, detail, created_at, updated_at)
           SELECT 'gp247_cart', code, key, value, {global}, sort, NULLIF(detail, ''), now(), now()
           FROM jsonb_to_recordset(CAST({payload} AS jsonb))
                AS x(code varchar, key varchar, value text, sort integer, detail varchar)
           ON CONFLICT (key, store_id) DO NOTHING"#
    )
    .update()
        .await?;

    let labels: Vec<(String, String, String, String)> = serde_json::from_str(SHOP_ADMIN_TRANSLATIONS)?;
    let rows: Vec<TranslationRow<'_>> = labels
        .iter()
        .map(|(code, text, position, location)| TranslationRow {
            code,
            text,
            position,
            location,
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

    if config > 0 {
        let repository = laravel::resolve::<CoreConfigRepository>().await?;
        repository.invalidate(&StoreId::global()).await?;
        if store_rows > 0 {
            repository.invalidate(&StoreId::root()).await?;
        }
    }
    if translations > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    let order_labels = super::seed_order::seed_order_labels().await?;
    Ok(SeedReport {
        config,
        translations: translations + order_labels,
        statuses: 0,
    })
}

/// Inserts the missing settings the root store keeps in its own rows (mails, list sizes, header links, captcha),
/// as S-Cart PHP `DataShopDefaultSeeder` does; existing rows are never changed. Returns how many were added.
async fn seed_store_settings() -> laravel::Result<u64> {
    let seed = store_seed();
    let rows: Vec<ConfigRow<'_>> = seed
        .iter()
        .map(|(code, key, value, sort, detail)| ConfigRow {
            code,
            key,
            value,
            sort: *sort,
            detail,
        })
        .collect();
    let payload = serde_json::to_string(&rows)?;
    let root = StoreId::root();
    let root = root.as_str();
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id, sort, detail, created_at, updated_at)
           SELECT 'gp247_cart', code, key, value, {root}, sort, NULLIF(detail, ''), now(), now()
           FROM jsonb_to_recordset(CAST({payload} AS jsonb))
                AS x(code varchar, key varchar, value text, sort integer, detail varchar)
           ON CONFLICT (key, store_id) DO NOTHING"#
    )
    .update()
    .await
}

/// Add the catalog switches of the shop configuration and the labels of the catalog screens; existing rows are
/// never changed.
#[command("gp247:seed-shop-admin")]
pub async fn seed_shop_admin_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-shop-admin", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts missing rows, never updates or deletes.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let added = seed_shop_admin().await?;
        Ok(report.success(console, json!(added), |console| {
            console.info(format!(
                "Added {} configuration row(s), {} label(s) and {} status(es).",
                added.config, added.translations, added.statuses
            ));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_row_has_four_fields_and_a_known_locale() {
        let labels: Vec<(String, String, String, String)> = serde_json::from_str(SHOP_ADMIN_TRANSLATIONS).unwrap();
        assert!(!labels.is_empty());
        for (code, text, position, locale) in &labels {
            assert!(code.starts_with(&format!("{position}.")), "{code} under {position}");
            assert!(!text.is_empty(), "{code}");
            assert!(["en", "vi", "ja"].contains(&locale.as_str()), "{code} {locale}");
        }
        for locale in ["en", "vi"] {
            let keys: Vec<&str> = labels.iter().filter(|l| l.3 == locale).map(|l| l.0.as_str()).collect();
            let english: Vec<&str> = labels.iter().filter(|l| l.3 == "en").map(|l| l.0.as_str()).collect();
            assert_eq!(keys, english, "{locale} has the same keys as en");
        }
    }
}
