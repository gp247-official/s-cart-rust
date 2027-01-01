//! What a site needs for MCP besides the program: the labels of its screens and the two permissions roles are given. Nothing already
//! there is changed.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-package-install

use gp247_core::CoreConfig;
use gp247_core::compat_foundation::infrastructure::routes::normalize_prefix;
use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::installer_deploy::application::steps::{InstallContext, InstallStep, StepFuture, StepKind};
use laravel::db;
use serde::Serialize;

/// Labels, one `[key, text, position, locale]` row each.
const LABELS: &str = include_str!("../../../resources/seed/mcp_languages.json");
/// Permissions: slug, name, and the screens below the admin prefix.
const PERMISSIONS: [(&str, &str, &[&str]); 2] = [
    (
        "mcp.use",
        "MCP server — use (own tokens)",
        &["mcp/tokens", "mcp/tokens/*"],
    ),
    ("mcp.configure", "MCP server — configure", &["mcp/settings"]),
];

/// A label as inserted.
#[derive(Serialize)]
struct Label<'a> {
    code: &'a str,
    text: &'a str,
    position: &'a str,
    location: &'a str,
}

/// Adds the labels a site lacks; returns how many.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-package-install
pub async fn seed_labels() -> laravel::Result<u64> {
    let labels: Vec<(String, String, String, String)> = serde_json::from_str(LABELS)?;
    let rows: Vec<Label<'_>> = labels
        .iter()
        .map(|(code, text, position, location)| Label {
            code,
            text,
            position,
            location,
        })
        .collect();
    let payload = serde_json::to_string(&rows)?;
    let added = db::query!(
        "INSERT INTO gp247_languages (code, text, position, location)
         SELECT code, text, position, location
         FROM jsonb_to_recordset(CAST({payload} AS jsonb)) AS x(code varchar, text text, position varchar, location varchar)
         ON CONFLICT (code, location) DO NOTHING"
    )
    .update()
    .await?;
    if added > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    Ok(added)
}

/// Adds the permissions a site lacks; returns how many.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-package-install
pub async fn seed_permissions() -> laravel::Result<u64> {
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    let mut added = 0;
    for (slug, name, screens) in PERMISSIONS {
        let uris: Vec<String> = screens.iter().map(|screen| format!("ANY::{prefix}/{screen}")).collect();
        let uri = uris.join(",");
        added += db::query!(
            "INSERT INTO gp247_admin_permission (name, slug, http_uri, created_at, updated_at)
             SELECT {name}, {slug}, {uri}, now(), now()
             WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_permission WHERE slug = {slug} OR name = {name})"
        )
        .update()
        .await?;
    }
    Ok(added)
}

/// Both, at every installation and update.
pub struct McpDefaults;

impl InstallStep for McpDefaults {
    fn name(&self) -> &'static str {
        "mcp.defaults"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async { Ok(seed_labels().await? + seed_permissions().await?) })
    }
}
