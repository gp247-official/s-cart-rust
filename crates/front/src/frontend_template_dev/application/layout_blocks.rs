//! Reads the layout blocks an administrator placed (`gp247_front_layout_block`) for a store and template. A block
//! of kind `page` shows the content of a page of the same store, in the current language (ADR-front-admin-layout-
//! block-pickers decision 5), cleaned as the page itself is: more people write pages than the administrators who may write
//! `html` blocks.
// @aidlc-unit frontend-template-dev
// @aidlc-unit front-admin
// @aidlc-story US-TPL-plugin-layout-block-views
// @aidlc-story US-FADM-004
// @aidlc-adr ADR-frontend-template-dev-named-blocks-and-hooks
// @aidlc-adr ADR-front-admin-layout-block-pickers

use std::collections::HashMap;

use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::kernel::StoreId;
use laravel::db;

use crate::frontend_template_dev::domain::blocks::{BlockKind, LayoutBlock};
use crate::storefront::domain::rich_content;

/// A row as stored.
#[derive(Debug, db::FromRow)]
struct LayoutBlockRow {
    name: String,
    position: String,
    page: Option<String>,
    kind: String,
    text: Option<String>,
    sort: i32,
}

/// Active blocks of `store` for template `template`, as PHP selects them (`status = 1`). A `page` block becomes
/// the HTML of its page (skipped when the page is missing or switched off); rows of an unknown kind are skipped.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
pub async fn active_blocks(store: &StoreId, template: &str) -> laravel::Result<Vec<LayoutBlock>> {
    let store = store.as_str();
    let rows = db::query!(
        r#"SELECT name, position, page, "type" AS kind, text, sort FROM gp247_front_layout_block
           WHERE status = 1 AND store_id = {store} AND template = {template}"#
    )
    .select_as::<LayoutBlockRow>()
    .await?;
    let aliases: Vec<String> = rows
        .iter()
        .filter(|row| row.kind == "page")
        .filter_map(|row| row.text.clone())
        .collect();
    let contents = page_contents(store, &aliases).await?;
    let mut blocks = Vec::with_capacity(rows.len());
    for row in rows {
        let (kind, text) = if row.kind == "page" {
            match row.text.as_deref().and_then(|alias| contents.get(alias)) {
                Some(content) => (BlockKind::Html, content.clone()),
                None => {
                    tracing::debug!(block = %row.name, "page block skipped: no active page with that alias");
                    continue;
                }
            }
        } else {
            match BlockKind::parse(&row.kind) {
                Some(kind) => (kind, row.text.unwrap_or_default()),
                None => continue,
            }
        };
        blocks.push(LayoutBlock {
            name: row.name,
            position: row.position,
            page: row.page.unwrap_or_default(),
            kind,
            text,
            sort: row.sort,
        });
    }
    Ok(blocks)
}

/// A page alias and its content.
#[derive(Debug, db::FromRow)]
struct PageContent {
    alias: String,
    content: Option<String>,
}

/// Contents of the active pages `aliases` of `store`, each in the current language else in its first language,
/// in one query.
async fn page_contents(store: &str, aliases: &[String]) -> laravel::Result<HashMap<String, String>> {
    if aliases.is_empty() {
        return Ok(HashMap::new());
    }
    let locale = current_locale();
    let locale = locale.as_str();
    let aliases = aliases.to_vec();
    let rows = db::query!(
        "SELECT DISTINCT ON (p.alias) p.alias, d.content FROM gp247_front_page p
         JOIN gp247_front_page_description d ON d.page_id = p.id
         WHERE p.store_id = {store} AND p.status = 1 AND p.alias IN ({...aliases})
         ORDER BY p.alias, (d.lang = {locale}) DESC, d.lang"
    )
    .select_as::<PageContent>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.alias, rich_content::clean(&row.content.unwrap_or_default())))
        .collect())
}
