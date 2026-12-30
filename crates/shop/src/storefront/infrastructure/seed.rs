//! Seeds the texts of the storefront's customer pages and messages (only missing rows; texts the owner changed survive
//! every run).
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-LW-email-verify-signed-link

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::db;
use serde_json::json;

const STOREFRONT_TRANSLATIONS: &str = include_str!("../../../resources/seed/storefront_languages.json");

/// Inserts the missing texts; returns how many were added.
///
/// # Errors
///
/// Database, container or cache failures.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn seed_storefront() -> laravel::Result<u64> {
    let added = db::query!(
        "INSERT INTO gp247_languages (code, text, position, location)
         SELECT value->>0, value->>1, value->>2, value->>3
         FROM jsonb_array_elements(CAST({STOREFRONT_TRANSLATIONS} AS jsonb))
         ON CONFLICT (code, location) DO NOTHING"
    )
    .update()
    .await?;
    if added > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    Ok(added)
}

/// `gp247:seed-storefront` — adds the missing storefront texts.
///
/// # Errors
///
/// Console or database failures.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[command("gp247:seed-storefront")]
pub async fn seed_storefront_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-storefront", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts missing rows, never updates or deletes.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let added = seed_storefront().await?;
        Ok(report.success(console, json!({ "translations": added }), |console| {
            console.info(format!("Added {added} storefront text(s)."));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_exists_in_the_three_languages_under_its_group() {
        let rows: Vec<(String, String, String, String)> =
            serde_json::from_str(STOREFRONT_TRANSLATIONS).expect("text file");
        let mut languages: std::collections::BTreeMap<&str, Vec<&str>> = std::collections::BTreeMap::new();
        for (code, text, position, location) in &rows {
            assert!(code.starts_with(position.as_str()), "{code}");
            assert!(!text.trim().is_empty(), "{code}");
            languages.entry(code).or_default().push(location);
        }
        assert!(languages.len() > 20);
        for (code, found) in languages {
            assert_eq!(found, ["en", "vi", "ja"], "{code}");
        }
    }
}
