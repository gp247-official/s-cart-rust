//! Seeds the labels the address Unit adds and the labels every registered address provider ships (only missing
//! rows; texts the owner changed survive every run).
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-story US-shop-address-data-endpoints

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::db;
use serde::Serialize;
use serde_json::json;

use crate::shop_address::application::providers::AddressProviders;

const SHOP_ADDRESS_TRANSLATIONS: &str = include_str!("../../../resources/seed/shop_address_languages.json");

#[derive(Serialize)]
struct TranslationRow {
    code: String,
    text: String,
    position: String,
    location: String,
}

/// Group (`position`) of a translation key: its part before the last dot.
fn group_of(key: &str) -> String {
    key.rsplit_once('.').map_or(key, |(group, _)| group).to_string()
}

/// Rows of the Unit's labels plus every provider's labels.
///
/// # Errors
///
/// A broken bundled label file.
fn rows(providers: &AddressProviders) -> laravel::Result<Vec<TranslationRow>> {
    let own: Vec<(String, String, String, String)> = serde_json::from_str(SHOP_ADDRESS_TRANSLATIONS)?;
    let mut rows: Vec<TranslationRow> = own
        .into_iter()
        .map(|(code, text, position, location)| TranslationRow {
            code,
            text,
            position,
            location,
        })
        .collect();
    for entry in providers.all() {
        for label in entry.provider.translations() {
            rows.push(TranslationRow {
                code: label.key.to_string(),
                text: label.text.to_string(),
                position: group_of(label.key),
                location: label.locale.to_string(),
            });
        }
    }
    Ok(rows)
}

/// Inserts the missing labels; returns how many were added.
///
/// # Errors
///
/// Database, container or cache failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
pub async fn seed_shop_address() -> laravel::Result<u64> {
    let providers = laravel::resolve::<AddressProviders>().await?;
    let payload = serde_json::to_string(&rows(&providers)?)?;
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

/// `gp247:seed-shop-address` — adds the missing address labels.
///
/// # Errors
///
/// Console or database failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
#[command("gp247:seed-shop-address")]
pub async fn seed_shop_address_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-shop-address", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts missing rows, never updates or deletes.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let added = seed_shop_address().await?;
        Ok(report.success(console, json!({ "translations": added }), |console| {
            console.info(format!("Added {added} address label(s)."));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_row_has_four_fields_and_a_known_locale() {
        let own: Vec<(String, String, String, String)> =
            serde_json::from_str(SHOP_ADDRESS_TRANSLATIONS).expect("label file");
        assert!(!own.is_empty());
        for (code, text, position, location) in own {
            assert!(code.starts_with(&position), "{code}");
            assert!(!text.is_empty(), "{code}");
            assert!(["en", "vi", "ja"].contains(&location.as_str()), "{code}");
        }
        assert_eq!(group_of("plugin.address_vn.province"), "plugin.address_vn");
        assert_eq!(group_of("plain"), "plain");
    }
}
