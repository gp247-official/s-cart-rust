//! Page duplicate (US-FADM-page-duplicate, ADR PHP `front-admin_page-duplicate` inherited): an allow-listed copy in
//! one transaction. The copy keeps the image and the store, is switched off, gets the first free `-copy` /
//! `-copy-N` alias of the store and every language row with "(copy)" in that row's language. Content SEO, custom
//! field values, redirects and the creation date are not copied.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-page-duplicate
// @aidlc-adr ADR-front-admin-page-duplicate

use laravel::db::{self, col, values};

use super::pages::{DESCRIPTIONS, Description, PageRow, TABLE, TITLE_MAX, descriptions_of};
use crate::front_admin::domain::text::{ALIAS_LIMIT, copy_suffix, copy_title};

/// Most alias candidates tried before giving up.
const MAX_CANDIDATES: u32 = 1000;
/// Label appended to the titles of a copy.
const SUFFIX_KEY: &str = "admin.page.duplicate_name_suffix";
/// Label used when a language has none.
const SUFFIX_FALLBACK: &str = "(copy)";

/// Why a duplicate was not made.
///
/// AI-DLC: unit front-admin · story US-FADM-page-duplicate
#[derive(Debug, thiserror::Error)]
pub enum DuplicateError {
    /// Every candidate alias is used in the store.
    #[error("no free alias for the copy")]
    AliasExhausted,
    /// Storage failure.
    #[error("database failure: {0}")]
    Database(laravel::Error),
}

/// A label row.
#[derive(Debug, db::FromRow)]
struct Label {
    location: String,
    text: String,
}

/// The first free alias of the copy of `alias` in `store`; the used copy aliases are read in one query.
async fn free_alias(alias: &str, store: &str) -> Result<String, DuplicateError> {
    let used: std::collections::HashSet<String> = db::table(TABLE)
        .filter(col("store_id").eq(store.to_string()) & col("alias").like("%-copy%".to_string()))
        .pluck::<String>("alias")
        .await
        .map_err(DuplicateError::Database)?
        .into_iter()
        .collect();
    (1..=MAX_CANDIDATES)
        .map(|n| copy_suffix(alias, n, ALIAS_LIMIT))
        .find(|candidate| !used.contains(candidate))
        .ok_or(DuplicateError::AliasExhausted)
}

/// Duplicates page `source` (loaded through the administrator's scope); returns the id of the copy.
///
/// # Errors
///
/// [`DuplicateError::AliasExhausted`] after [`MAX_CANDIDATES`] used aliases; database failures (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-page-duplicate
pub async fn duplicate(source: &PageRow) -> Result<String, DuplicateError> {
    let labels = db::table("gp247_languages")
        .select(["location", "text"])
        .filter(col("code").eq(SUFFIX_KEY.to_string()))
        .get::<Label>()
        .await
        .map_err(DuplicateError::Database)?;
    let suffix = |lang: &str| {
        labels
            .iter()
            .find(|label| label.location == lang)
            .map_or(SUFFIX_FALLBACK, |label| label.text.as_str())
            .to_string()
    };
    // WHY: two administrators duplicating at once may pick the same alias; accepted as in PHP (no unique index).
    let alias = free_alias(&source.alias, &source.store_id).await?;
    let id = laravel::str::uuid7().to_string();
    let source = source.clone();
    let copied = id.clone();
    db::transaction(async |_| {
        let now = laravel::now();
        db::table(TABLE)
            .insert(values! {
                id: copied.as_str(), image: source.image.clone(), alias: alias.as_str(), status: 0,
                store_id: source.store_id.as_str(), created_at: now.clone(), updated_at: now,
            })
            .await?;
        let rows: Vec<Description> = descriptions_of(&source.id).await?;
        if !rows.is_empty() {
            let values: Vec<_> = rows
                .iter()
                .map(|d| {
                    values! {
                        page_id: copied.as_str(), lang: d.lang.as_str(),
                        name: copy_title(d.name.as_deref().unwrap_or(""), &suffix(&d.lang), TITLE_MAX),
                        keyword: d.keyword.clone(), description: d.description.clone(), content: d.content.clone(),
                    }
                })
                .collect();
            db::table(DESCRIPTIONS).insert(values).await?;
        }
        Ok(())
    })
    .await
    .map_err(DuplicateError::Database)?;
    Ok(id)
}
