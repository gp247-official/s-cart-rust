//! Console command of the seo Unit: `gp247:seo-sitemap-rebuild` moves every store's sitemap to a new version, so
//! its files are written again (ADR-seo-sitemap-build).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-seo-sitemap-build

use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use serde_json::json;

use crate::seo::application::sitemap::bump_all;

/// Rebuild the sitemap of every store.
#[command("gp247:seo-sitemap-rebuild")]
pub async fn sitemap_rebuild_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seo-sitemap-rebuild", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it deletes nothing; sitemap files are derived and rebuilt.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let stores = bump_all().await?;
        Ok(report.success(console, json!({ "stores": stores }), |console| {
            console.info(format!("Sitemap of {stores} store(s) queued for rebuild."));
        }))
    })
    .await
}
