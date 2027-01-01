//! SEO of one content (`gp247_front_seo_meta` per content, `gp247_front_seo_meta_description` per language): read
//! for the page in at most one query, cached per content version (ADR-seo-head-resolution). Writing and the admin
//! panel come with the second half of the bolt.
// @aidlc-unit seo
// @aidlc-story US-SEO-content-meta
// @aidlc-story US-SEO-content-index-control
// @aidlc-adr ADR-seo-head-resolution

use std::collections::BTreeMap;
use std::time::Duration;

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::compat_foundation::application::content_cache;
use gp247_core::kernel::StoreId;
use laravel::db::{self, col};
use serde::{Deserialize, Serialize};

use super::registry::registry;
use super::url_lifecycle::urls_by_language;

/// Cache version group of content SEO; moved after every committed write.
pub const SEO_META_GROUP: &str = "front.seo_meta";
/// Longest a cached copy lives when no write moved the group.
const META_TTL: Duration = Duration::from_secs(600);

/// What an administrator set for one content in one language (blank values read as absent).
///
/// AI-DLC: unit seo · story US-SEO-content-meta
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentSeo {
    /// Keep out of search results.
    pub noindex: bool,
    /// Do not follow links.
    pub nofollow: bool,
    /// Share image.
    pub og_image: Option<String>,
    /// Title, printed as typed.
    pub title: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Canonical URL.
    pub canonical: Option<String>,
}

impl ContentSeo {
    /// `(noindex, nofollow)`.
    pub fn robots_flags(&self) -> (bool, bool) {
        (self.noindex, self.nofollow)
    }
}

/// Row as selected.
#[derive(Debug, db::FromRow)]
struct MetaRow {
    noindex: i32,
    nofollow: i32,
    og_image: Option<String>,
    title: Option<String>,
    description: Option<String>,
    canonical: Option<String>,
}

/// `value` unless blank.
fn present(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty())
}

/// SEO of content `id` of type `content_type` in `lang`; `None` when nothing was set or the type is not declared.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn read(content_type: &str, id: &str, lang: &str) -> laravel::Result<Option<ContentSeo>> {
    if registry().await.content_type(content_type).is_none() {
        tracing::warn!(content_type, "seo read for a content type nobody declared");
        return Ok(None);
    }
    let key = format!("gp247:seo:meta:{content_type}:{id}:{lang}");
    let (content_type, id, lang) = (content_type.to_string(), id.to_string(), lang.to_string());
    content_cache::remember(&[SEO_META_GROUP], &key, META_TTL, async move || {
        load(&content_type, &id, &lang).await
    })
    .await
}

/// One query: the content row and its row in `lang`.
async fn load(content_type: &str, id: &str, lang: &str) -> laravel::Result<Option<ContentSeo>> {
    let rows = db::query!(
        "SELECT m.noindex::int4 AS noindex, m.nofollow::int4 AS nofollow, m.og_image,
                d.title, d.description, d.canonical
         FROM gp247_front_seo_meta m
         LEFT JOIN gp247_front_seo_meta_description d ON d.seo_meta_id = m.id AND d.lang = {lang}
         WHERE m.type = {content_type} AND m.content_id = {id}
         LIMIT 1"
    )
    .select_as::<MetaRow>()
    .await?;
    Ok(rows.into_iter().next().map(|row| ContentSeo {
        noindex: row.noindex == 1,
        nofollow: row.nofollow == 1,
        og_image: present(row.og_image),
        title: present(row.title),
        description: present(row.description),
        canonical: present(row.canonical),
    }))
}

/// Longest SEO title.
pub const MAX_TITLE: usize = 255;
/// Longest SEO description.
pub const MAX_DESCRIPTION: usize = 500;
/// Longest canonical URL.
pub const MAX_URL: usize = 500;
/// Longest share image path.
pub const MAX_IMAGE: usize = 255;

/// The per-language part of the SEO panel.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeoPanelText {
    /// SEO title.
    pub title: String,
    /// SEO description.
    pub description: String,
    /// Canonical URL.
    pub canonical: String,
}

/// What the SEO panel of an edit screen posts, and shows.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeoPanelInput {
    /// Keep out of search results.
    pub noindex: bool,
    /// Do not follow links.
    pub nofollow: bool,
    /// Share image path.
    pub og_image: String,
    /// Texts per language code.
    pub desc: BTreeMap<String, SeoPanelText>,
}

/// What the SEO panel of an edit screen shows: its values and the saved content's public address per language.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SeoPanelView {
    /// Values of the panel.
    #[serde(flatten)]
    pub values: SeoPanelInput,
    /// Public address by language code (empty for a content not saved yet).
    pub urls: BTreeMap<String, String>,
}

/// Why a panel field was refused.
///
/// AI-DLC: unit seo · story US-SEO-content-index-control
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeoRule {
    /// More than `max` characters.
    TooLong {
        /// Limit in characters.
        max: usize,
    },
    /// Not an absolute `http` / `https` URL.
    NotWebUrl,
}

/// A refused panel field (`seo.desc.vi.canonical`).
///
/// AI-DLC: unit seo · story US-SEO-content-index-control
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeoProblem {
    /// Field as the form posts it.
    pub field: String,
    /// Rule broken.
    pub rule: SeoRule,
}

/// Texts of one language ready to be written: `(lang, title, description, canonical)`.
type LanguageTexts = (String, Option<String>, Option<String>, Option<String>);

/// Panel values ready to be written: blank texts dropped, languages limited to the active ones.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeoMetaValues {
    noindex: bool,
    nofollow: bool,
    og_image: Option<String>,
    texts: Vec<LanguageTexts>,
}

impl SeoMetaValues {
    /// Whether nothing is set (the content then has no SEO row at all).
    pub fn is_empty(&self) -> bool {
        !self.noindex
            && !self.nofollow
            && self.og_image.is_none()
            && self
                .texts
                .iter()
                .all(|(_, t, d, c)| t.is_none() && d.is_none() && c.is_none())
    }
}

/// `value` as plain text (control characters and outer spaces dropped), `None` when blank.
fn clean(value: &str) -> Option<String> {
    let text: String = value.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Checks the panel: lengths, canonical URLs absolute `http(s)`; texts of languages not in `languages` are ignored.
///
/// # Errors
///
/// Every refused field, named `seo.<…>`.
///
/// AI-DLC: unit seo · story US-SEO-content-index-control
pub fn review(input: &SeoPanelInput, languages: &[String]) -> Result<SeoMetaValues, Vec<SeoProblem>> {
    let mut problems = Vec::new();
    let mut check = |field: String, value: Option<String>, max: usize| -> Option<String> {
        match value {
            Some(text) if text.chars().count() > max => {
                problems.push(SeoProblem {
                    field,
                    rule: SeoRule::TooLong { max },
                });
                None
            }
            other => other,
        }
    };
    let og_image = check("seo.og_image".to_string(), clean(&input.og_image), MAX_IMAGE);
    let mut texts = Vec::new();
    for lang in languages {
        let Some(text) = input.desc.get(lang) else {
            texts.push((lang.clone(), None, None, None));
            continue;
        };
        let title = check(format!("seo.desc.{lang}.title"), clean(&text.title), MAX_TITLE);
        let description = check(
            format!("seo.desc.{lang}.description"),
            clean(&text.description),
            MAX_DESCRIPTION,
        );
        let canonical = check(format!("seo.desc.{lang}.canonical"), clean(&text.canonical), MAX_URL);
        texts.push((lang.clone(), title, description, canonical));
    }
    for (lang, _, _, canonical) in &texts {
        if let Some(url) = canonical
            && !is_web_url(url)
        {
            problems.push(SeoProblem {
                field: format!("seo.desc.{lang}.canonical"),
                rule: SeoRule::NotWebUrl,
            });
        }
    }
    if problems.is_empty() {
        Ok(SeoMetaValues {
            noindex: input.noindex,
            nofollow: input.nofollow,
            og_image,
            texts,
        })
    } else {
        Err(problems)
    }
}

/// Whether `url` is an absolute `http` / `https` URL with a host.
fn is_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["http://", "https://"].iter().any(|scheme| {
        lower.strip_prefix(scheme).is_some_and(|rest| {
            let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
            !host.is_empty() && !host.contains(char::is_whitespace)
        })
    }) && !url.contains(char::is_whitespace)
}

/// The panel state of content `id` (blank for a new content or one without SEO), for `languages`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn panel(content_type: &str, id: Option<&str>, languages: &[String]) -> laravel::Result<SeoPanelView> {
    Ok(SeoPanelView {
        values: panel_values(content_type, id, languages).await?,
        urls: match id {
            Some(id) => public_urls(content_type, id, languages).await?,
            None => BTreeMap::new(),
        },
    })
}

/// Public address of the saved content `id` per language of `languages` (empty for a type without address).
async fn public_urls(content_type: &str, id: &str, languages: &[String]) -> laravel::Result<BTreeMap<String, String>> {
    #[derive(db::FromRow)]
    struct Address {
        alias: String,
        store_id: String,
    }
    let Some(kind) = registry().await.content_type(content_type).cloned() else {
        return Ok(BTreeMap::new());
    };
    let (Some(source), true) = (&kind.source, kind.url.is_some()) else {
        return Ok(BTreeMap::new());
    };
    let rows = db::table(source.table)
        .select(["alias", "store_id"])
        .filter(col("id").eq(id.to_string()))
        .get::<Address>()
        .await?;
    let Some(address) = rows.into_iter().next() else {
        return Ok(BTreeMap::new());
    };
    let urls = urls_by_language(&StoreId::parse(&address.store_id)?, &kind, &address.alias).await;
    Ok(languages
        .iter()
        .filter_map(|lang| {
            urls.iter()
                .find(|(known, _)| known.as_ref().is_none_or(|known| known == lang))
                .map(|(_, url)| (lang.clone(), url.clone()))
        })
        .collect())
}

/// The values of the panel.
async fn panel_values(content_type: &str, id: Option<&str>, languages: &[String]) -> laravel::Result<SeoPanelInput> {
    let mut state = SeoPanelInput {
        desc: languages
            .iter()
            .map(|lang| (lang.clone(), SeoPanelText::default()))
            .collect(),
        ..SeoPanelInput::default()
    };
    let Some(id) = id else {
        return Ok(state);
    };
    for lang in languages {
        if let Some(row) = load(content_type, id, lang).await? {
            state.noindex = row.noindex;
            state.nofollow = row.nofollow;
            state.og_image = row.og_image.unwrap_or_default();
            state.desc.insert(
                lang.clone(),
                SeoPanelText {
                    title: row.title.unwrap_or_default(),
                    description: row.description.unwrap_or_default(),
                    canonical: row.canonical.unwrap_or_default(),
                },
            );
        }
    }
    Ok(state)
}

/// Writes the SEO of content `id` inside the caller's transaction: nothing set → no row at all; else the content
/// row and one row per language that has a value. Call [`changed`] after the commit.
///
/// # Errors
///
/// Database failures; an undeclared content type writes nothing (logged).
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn save(content_type: &str, id: &str, values: &SeoMetaValues) -> laravel::Result<()> {
    if registry().await.content_type(content_type).is_none() {
        tracing::warn!(
            content_type,
            "seo save for a content type nobody declared; nothing written"
        );
        return Ok(());
    }
    let (noindex, nofollow) = (i32::from(values.noindex), i32::from(values.nofollow));
    let og_image = values.og_image.clone();
    let rows = db::query!(
        "INSERT INTO gp247_front_seo_meta (type, content_id, noindex, nofollow, og_image, created_at, updated_at)
         VALUES ({content_type}, {id}, {noindex}, {nofollow}, {og_image}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
         ON CONFLICT (type, content_id) DO UPDATE
            SET noindex = EXCLUDED.noindex, nofollow = EXCLUDED.nofollow, og_image = EXCLUDED.og_image,
                updated_at = CURRENT_TIMESTAMP
         RETURNING id"
    )
    .select_as::<i64>()
    .await?;
    let Some(meta) = rows.first().copied() else {
        return Ok(());
    };
    for (lang, title, description, canonical) in &values.texts {
        db::query!("DELETE FROM gp247_front_seo_meta_description WHERE seo_meta_id = {meta} AND lang = {lang}")
            .delete()
            .await?;
        if title.is_some() || description.is_some() || canonical.is_some() {
            db::query!(
                "INSERT INTO gp247_front_seo_meta_description (seo_meta_id, lang, title, description, canonical)
                 VALUES ({meta}, {lang}, {title}, {description}, {canonical})"
            )
            .insert()
            .await?;
        }
    }
    if values.is_empty() {
        // WHY only when nothing is left: a language that is switched off keeps its texts for the day it comes back.
        db::query!(
            "DELETE FROM gp247_front_seo_meta m WHERE m.id = {meta}
             AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta_description d WHERE d.seo_meta_id = m.id)"
        )
        .delete()
        .await?;
    }
    Ok(())
}

/// Removes the SEO of contents `ids` (inside the caller's transaction, when it deletes them).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn forget(content_type: &str, ids: &[String]) -> laravel::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    db::query!(
        "DELETE FROM gp247_front_seo_meta_description WHERE seo_meta_id IN
         (SELECT id FROM gp247_front_seo_meta WHERE type = {content_type} AND content_id IN ({...ids}))"
    )
    .delete()
    .await?;
    db::query!("DELETE FROM gp247_front_seo_meta WHERE type = {content_type} AND content_id IN ({...ids})")
        .delete()
        .await?;
    Ok(())
}

/// Tells every process that content SEO changed; call after the write committed. A failure is logged: readers
/// fall back to the cache lifetime.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn changed() {
    if let Err(error) = CacheStoreVersion.bump(SEO_META_GROUP).await {
        tracing::warn!(%error, "content seo version could not be moved; pages may show old values for a while");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(canonical: &str, title: &str) -> SeoPanelInput {
        let mut desc = std::collections::BTreeMap::new();
        desc.insert(
            "en".to_string(),
            SeoPanelText {
                title: title.into(),
                description: "  ".into(),
                canonical: canonical.into(),
            },
        );
        desc.insert(
            "xx".to_string(),
            SeoPanelText {
                title: "ignored".into(),
                ..SeoPanelText::default()
            },
        );
        SeoPanelInput {
            desc,
            ..SeoPanelInput::default()
        }
    }

    #[test]
    fn blank_panels_are_empty_and_inactive_languages_are_ignored() {
        let values = review(&input("", "  "), &["en".to_string()]).unwrap();
        assert!(values.is_empty());
        let values = review(&input("https://shop.test/x", "T"), &["en".to_string()]).unwrap();
        assert!(!values.is_empty());
        assert_eq!(values.texts.len(), 1);
    }

    #[test]
    fn canonical_urls_must_be_absolute_web_urls_and_texts_bounded() {
        for bad in ["/relative", "javascript:alert(1)", "ftp://x", "https://", "https://a b"] {
            let problems = review(&input(bad, ""), &["en".to_string()]).unwrap_err();
            assert_eq!(
                problems[0],
                SeoProblem {
                    field: "seo.desc.en.canonical".into(),
                    rule: SeoRule::NotWebUrl
                },
                "{bad}"
            );
        }
        let problems = review(&input("", &"t".repeat(256)), &["en".to_string()]).unwrap_err();
        assert_eq!(problems[0].rule, SeoRule::TooLong { max: 255 });
    }
}
