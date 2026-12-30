//! Seeds what payment requests need and S-Cart PHP seeds at install: the screen permission `payment.request`, the
//! pay-out permission `payment.request.settle_out` (same slugs and URIs as PHP), the payment step switch `use_payment`
//! (on) and the labels. Only missing rows are added, so values the owner changed survive every run.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-admin-screen
// @aidlc-story US-payment-request-plugin-readiness-check
// @aidlc-adr ADR-payment-request-admin-and-pay-page

use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::routes::normalize_prefix;
use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::kernel::StoreId;
use gp247_core::rbac::application::manage::invalidate as invalidate_grants;
use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::db;
use serde::Serialize;
use serde_json::json;

use super::routes::{SCREEN_PATH, SETTLE_OUT_PATH};
use crate::payment_request::application::settings::USE_PAYMENT;

/// Labels of the Unit (`[key, text, group, locale]`).
const LABELS: &str = include_str!("../../../resources/seed/payment_request_languages.json");

/// A label row.
#[derive(Serialize)]
struct TranslationRow<'a> {
    code: &'a str,
    text: &'a str,
    position: &'a str,
    location: &'a str,
}

/// Rows the seed added.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SeedReport {
    /// Permissions added.
    pub permissions: u64,
    /// Configuration rows added.
    pub config: u64,
    /// Labels added.
    pub translations: u64,
}

/// The two permissions with the admin prefix `prefix` (without slashes): `(name, slug, http_uri)`.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub fn permissions(prefix: &str) -> [(&'static str, &'static str, String); 2] {
    [
        (
            "Payment requests",
            "payment.request",
            format!("GET::{prefix}/{SCREEN_PATH},ANY::{prefix}/{SCREEN_PATH}/*"),
        ),
        (
            "Payment requests - pay out",
            "payment.request.settle_out",
            format!("POST::{prefix}/{SETTLE_OUT_PATH}"),
        ),
    ]
}

/// Adds the missing permissions, the `use_payment` switch and the labels.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn seed_payment_request() -> laravel::Result<SeedReport> {
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix)
        .trim_matches('/')
        .to_string();
    let mut added = 0;
    for (name, slug, http_uri) in permissions(&prefix) {
        added += db::query!(
            "INSERT INTO gp247_admin_permission (name, slug, http_uri, created_at, updated_at)
             SELECT {name}, {slug}, {http_uri}, now(), now()
             WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_permission WHERE slug = {slug}::text OR name = {name}::text)"
        )
        .update()
        .await?;
    }
    let global = StoreId::GLOBAL;
    let config = db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id, sort, detail, created_at, updated_at)
           VALUES ('gp247_cart', 'order_config', {USE_PAYMENT}, '1', {global}, 0, 'admin.order_config.use_payment', now(), now())
           ON CONFLICT (key, store_id) DO NOTHING"#
    )
    .update()
    .await?;
    let labels: Vec<(String, String, String, String)> = serde_json::from_str(LABELS)?;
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
    if added > 0 {
        invalidate_grants().await?;
    }
    if config > 0 {
        laravel::resolve::<CoreConfigRepository>()
            .await?
            .invalidate(&StoreId::global())
            .await?;
    }
    if translations > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    Ok(SeedReport {
        permissions: added,
        config,
        translations,
    })
}

/// `gp247:seed-payment-request`.
///
/// # Errors
///
/// Database or console failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[command("gp247:seed-payment-request")]
pub async fn seed_payment_request_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-payment-request", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts missing rows, never updates or deletes.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let added = seed_payment_request().await?;
        Ok(report.success(console, json!(added), |console| {
            console.info(format!(
                "Added {} permission(s), {} configuration row(s) and {} label(s).",
                added.permissions, added.config, added.translations
            ));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_permissions_keep_the_php_slugs_and_uris() {
        let [screen, out] = permissions("gp247_admin");
        assert_eq!(screen.1, "payment.request");
        assert_eq!(
            screen.2,
            "GET::gp247_admin/payment_request,ANY::gp247_admin/payment_request/*"
        );
        assert_eq!(out.1, "payment.request.settle_out");
        assert_eq!(out.2, "POST::gp247_admin/payment_request_settle_out");
        let labels: Vec<(String, String, String, String)> = serde_json::from_str(LABELS).unwrap();
        let codes = |lang: &str, group: &str| -> Vec<&str> {
            labels
                .iter()
                .filter(|label| label.3 == lang && label.0.starts_with(group))
                .map(|label| label.0.as_str())
                .collect()
        };
        assert_eq!(codes("en", ""), codes("vi", ""), "every label has en and vi");
        // WHY these in Japanese too: they are on the page of the payer, not of the shopkeeper.
        let mut japanese = codes("ja", "front.payment_request.");
        let mut english = codes("en", "front.payment_request.");
        japanese.sort_unstable();
        english.sort_unstable();
        assert_eq!(japanese, english);
    }
}
