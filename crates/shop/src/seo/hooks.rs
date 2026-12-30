//! What the catalog write services call so SEO follows products, categories and brands
//! (ADR-seo-admin-panel-integration, ADR-seo-url-lifecycle-events): the SEO panel checked with the form and saved in
//! the same transaction, the content's SEO removed with it, and the change announced for redirects, IndexNow and
//! the sitemap.
// @aidlc-unit seo
// @aidlc-story US-SEO-content-meta
// @aidlc-story US-SEO-content-index-control
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-adr ADR-seo-admin-panel-integration
// @aidlc-adr ADR-seo-url-lifecycle-events

use gp247_front::seo::application::content_meta::{self, SeoMetaValues, SeoPanelInput, SeoPanelView, SeoRule};
use gp247_front::seo::application::events::SeoContentChanged;
use laravel::db::{self, col};

use crate::shop_admin::application::records::active_languages;
use crate::shop_admin::domain::problems::{CatalogRule, Problems};

/// A content about to be deleted.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
#[derive(Debug, Clone, db::FromRow)]
pub struct Gone {
    /// Id.
    pub id: String,
    /// Alias it lived at.
    pub alias: String,
    /// Owning store.
    pub store_id: String,
}

/// The SEO panel of a catalog form, checked: refused fields are recorded in `problems` (named `seo.<…>`).
///
/// # Errors
///
/// Database failures reading the active languages.
///
/// AI-DLC: unit seo · story US-SEO-content-index-control
pub async fn review(input: Option<&SeoPanelInput>, problems: &mut Problems) -> laravel::Result<Option<SeoMetaValues>> {
    let Some(input) = input else {
        return Ok(None);
    };
    let languages: Vec<String> = active_languages()
        .await?
        .into_iter()
        .map(|language| language.code)
        .collect();
    Ok(match content_meta::review(input, &languages) {
        Ok(values) => Some(values),
        Err(refused) => {
            for problem in refused {
                let rule = match problem.rule {
                    SeoRule::TooLong { max } => CatalogRule::TooLong { max },
                    SeoRule::NotWebUrl => CatalogRule::NotUrl,
                };
                problems.take::<()>(problem.field, Err(rule));
            }
            None
        }
    })
}

/// Alias of content `id` of `table` before a save (`None` for a new content).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub async fn alias_before(table: &'static str, id: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(id) = id else {
        return Ok(None);
    };
    Ok(db::table(table)
        .filter(col("id").eq(id.to_string()))
        .pluck::<String>("alias")
        .await?
        .into_iter()
        .next())
}

/// Inside the save transaction, after the content row is written: saves its SEO panel and announces the change.
///
/// # Errors
///
/// Database or queue failures (the save rolls back).
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn saved(
    kind: &str,
    id: &str,
    store: &str,
    old_alias: Option<&str>,
    alias: &str,
    active: bool,
    seo: Option<&SeoMetaValues>,
) -> laravel::Result<()> {
    if let Some(values) = seo {
        content_meta::save(kind, id, values).await?;
    }
    SeoContentChanged::saved(kind, id, store, old_alias, alias, active)
        .dispatch()
        .await
        .map(|_| ())
}

/// Inside the delete transaction, before the rows go: reads what is deleted and removes its SEO.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn deleting(kind: &str, table: &'static str, ids: &[String]) -> laravel::Result<Vec<Gone>> {
    let gone = db::table(table)
        .select(["id", "alias", "store_id"])
        .filter(col("id").is_in(ids))
        .get::<Gone>()
        .await?;
    content_meta::forget(kind, ids).await?;
    Ok(gone)
}

/// Inside the delete transaction, after the rows went: announces each deleted content.
///
/// # Errors
///
/// Queue failures (the delete rolls back).
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub async fn deleted(kind: &str, gone: &[Gone]) -> laravel::Result<()> {
    for content in gone {
        SeoContentChanged::deleted(kind, &content.id, &content.store_id, &content.alias)
            .dispatch()
            .await?;
    }
    Ok(())
}

/// After the commit: pages read the content's SEO again.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn committed() {
    content_meta::changed().await;
}

/// The SEO panel state an edit screen shows for content `id` of `kind` (blank for a new content).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn panel(kind: &str, id: Option<&str>) -> laravel::Result<SeoPanelView> {
    let languages: Vec<String> = active_languages()
        .await?
        .into_iter()
        .map(|language| language.code)
        .collect();
    content_meta::panel(kind, id, &languages).await
}
