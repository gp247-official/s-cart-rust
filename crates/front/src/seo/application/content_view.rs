//! The SEO of one content as a whole: what an administrator typed for it, and what search engines get in each language.
// @aidlc-unit seo
// @aidlc-story US-plugin-mcp-server-seo-read
// @aidlc-story US-SEO-content-meta

use std::collections::BTreeMap;

use gp247_core::kernel::StoreId;
use laravel::db::{self, col};

use super::config::settings;
use super::content_meta::{SeoPanelInput, panel};
use super::registry::registry;
use crate::seo::domain::robots::content_directive;
use crate::seo::domain::title::apply_template;

/// Directive of a page nobody keeps out.
const INDEXED: &str = "index, follow";

/// What search engines get of a content in one language.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShownSeo {
    /// Title of the page.
    pub title: String,
    /// Description.
    pub description: String,
    /// Canonical address.
    pub canonical: String,
    /// Robots directive.
    pub robots: String,
    /// Picture when shared.
    pub og_image: String,
}

/// The SEO of a content.
///
/// AI-DLC: unit seo · story US-plugin-mcp-server-seo-read
#[derive(Debug, Clone)]
pub struct ContentSeoView {
    /// Store of the content.
    pub store_id: String,
    /// What was typed in its panel.
    pub own: SeoPanelInput,
    /// What search engines get, by language.
    pub shown: BTreeMap<String, ShownSeo>,
}

/// The SEO of content `id` of `content_type` in `languages`; `None` when there is no such content.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-plugin-mcp-server-seo-read
pub async fn content_seo(
    content_type: &str,
    id: &str,
    languages: &[String],
) -> laravel::Result<Option<ContentSeoView>> {
    let registry = registry().await;
    let Some(source) = registry.content_type(content_type).and_then(|kind| kind.source.clone()) else {
        return Ok(None);
    };
    let found: Vec<(String, Option<String>)> = db::table(source.table)
        .select(["store_id", "image"])
        .filter(col("id").eq(id))
        .get()
        .await?;
    let Some((store_id, image)) = found.into_iter().next() else {
        return Ok(None);
    };
    let (texts_of, key) = match source.description_table {
        Some(table) => (table, source.foreign_key),
        None => (source.table, "id"),
    };
    let mut shown = BTreeMap::new();
    let view = panel(content_type, Some(id), languages).await?;
    let store = StoreId::parse(&store_id)?;
    let seo = settings(&store).await;
    for lang in languages {
        let mut rows = db::table(texts_of)
            .select([source.name_column])
            .add_select([source.description_column.unwrap_or(source.name_column)])
            .filter(col(key).eq(id));
        if source.description_table.is_some() {
            rows = rows.filter(col("lang").eq(lang.as_str()));
        }
        let texts: Option<(Option<String>, Option<String>)> = rows.first().await?;
        let (name, description) = texts.unwrap_or_default();
        let description = description.filter(|_| source.description_column.is_some());
        let site = db::query!(
            "SELECT COALESCE(name, '') FROM gp247_admin_store_description WHERE store_id = {store_id} AND lang = {lang}"
        )
        .scalar::<String>()
        .await?
        .unwrap_or_default();
        let typed = view.values.desc.get(lang).cloned().unwrap_or_default();
        let name = name.unwrap_or_default();
        let or = |typed: String, otherwise: String| if typed.is_empty() { otherwise } else { typed };
        let title = if name.is_empty() {
            String::new()
        } else {
            apply_template(
                &name,
                &seo.title_template(content_type),
                &seo.title_template("default"),
                &site,
            )
        };
        let flags = (view.values.noindex, view.values.nofollow);
        shown.insert(
            lang.clone(),
            ShownSeo {
                title: or(typed.title, title),
                description: or(typed.description, description.unwrap_or_default()),
                canonical: or(typed.canonical, view.urls.get(lang).cloned().unwrap_or_default()),
                robots: content_directive(Some(flags), None).unwrap_or_else(|| INDEXED.to_owned()),
                og_image: or(view.values.og_image.clone(), image.clone().unwrap_or_default()),
            },
        );
    }
    Ok(Some(ContentSeoView {
        store_id,
        own: view.values,
        shown,
    }))
}
