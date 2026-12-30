//! Labels the Rust front CMS screens add to the S-Cart PHP ones (ADR-front-admin-admin-plugin-registration
//! decision 4): `resources/seed/front_admin_languages.json`, inserted when missing by `gp247:seed-front-admin`.
//! Existing rows are never changed, so texts the owner edited survive every run.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-006
// @aidlc-adr ADR-front-admin-admin-plugin-registration

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::db;
use serde::Serialize;
use serde_json::json;

/// Labels of the front CMS screens, one `[key, text, position, locale]` row each.
const FRONT_ADMIN_TRANSLATIONS: &str = include_str!("../../../resources/seed/front_admin_languages.json");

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
/// AI-DLC: unit front-admin · story US-FADM-006
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SeedReport {
    /// Translation rows added.
    pub translations: u64,
}

/// Adds the missing labels of the front CMS screens; never changes an existing row.
///
/// # Errors
///
/// Invalid embedded seed; database or cache failures.
///
/// AI-DLC: unit front-admin · story US-FADM-006
pub async fn seed_front_admin() -> laravel::Result<SeedReport> {
    let labels: Vec<(String, String, String, String)> = serde_json::from_str(FRONT_ADMIN_TRANSLATIONS)?;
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
    if translations > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    Ok(SeedReport { translations })
}

/// Add the labels of the front CMS screens; existing rows are never changed.
#[command("gp247:seed-front-admin")]
pub async fn seed_front_admin_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-front-admin", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts missing rows, never updates or deletes.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let added = seed_front_admin().await?;
        Ok(report.success(console, json!(added), |console| {
            console.info(format!("Added {} label(s).", added.translations));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_row_has_four_fields_and_the_same_keys_in_each_locale() {
        let labels: Vec<(String, String, String, String)> = serde_json::from_str(FRONT_ADMIN_TRANSLATIONS).unwrap();
        assert!(!labels.is_empty());
        for (code, text, position, locale) in &labels {
            assert!(code.starts_with(&format!("{position}.")), "{code} under {position}");
            assert!(!text.is_empty(), "{code}");
            assert!(["en", "vi", "ja"].contains(&locale.as_str()), "{code} {locale}");
        }
        let keys =
            |locale: &str| -> Vec<&str> { labels.iter().filter(|l| l.3 == locale).map(|l| l.0.as_str()).collect() };
        assert_eq!(keys("vi"), keys("en"));
        assert_eq!(keys("ja"), keys("en"));
    }
}
