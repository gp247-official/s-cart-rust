//! Seeds the admin texts of `GoogleCaptcha` (only missing rows; texts the owner changed survive every run).
// @aidlc-unit plugin-manager
// @aidlc-story US-google-captcha-secret-at-rest

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::db;
use serde_json::json;

const TEXTS: &str = include_str!("../resources/seed/google_captcha_languages.json");

/// Inserts the missing texts; returns how many were added.
///
/// # Errors
///
/// Database, container or cache failures.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
pub async fn seed_texts() -> laravel::Result<u64> {
    let added = db::query!(
        "INSERT INTO gp247_languages (code, text, position, location)
         SELECT value->>0, value->>1, value->>2, value->>3
         FROM jsonb_array_elements(CAST({TEXTS} AS jsonb))
         ON CONFLICT (code, location) DO NOTHING"
    )
    .update()
    .await?;
    if added > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    Ok(added)
}

/// `gp247:seed-google-captcha` — adds the missing GoogleCaptcha texts.
///
/// # Errors
///
/// Console or database failures.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
#[command("gp247:seed-google-captcha")]
pub async fn seed_command(#[command(flatten)] format: OutputFormat, console: &mut Console) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-google-captcha", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts missing rows, never updates or deletes.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let added = seed_texts().await?;
        Ok(report.success(console, json!({ "translations": added }), |console| {
            console.info(format!("Added {added} GoogleCaptcha text(s)."));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_has_the_three_languages() {
        let rows: Vec<[String; 4]> = serde_json::from_str(TEXTS).expect("texts");
        for code in rows.iter().map(|row| &row[0]) {
            let langs: Vec<&str> = rows.iter().filter(|r| &r[0] == code).map(|r| r[3].as_str()).collect();
            assert_eq!(langs, ["en", "vi", "ja"], "{code}");
        }
    }
}
