//! Content of the store the storefront shows on every page — store profile, languages, banners, links — read once
//! per content version and cached (ADR-storefront-screen-context-contributors decision 5).
// @aidlc-unit storefront
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-adr ADR-storefront-screen-context-contributors

use std::time::Duration;

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::compat_foundation::application::content_cache;
use gp247_core::compat_foundation::application::store_directory::STORES_GROUP;
use gp247_core::compat_foundation::application::translation::LANG_GROUP;
use gp247_core::kernel::{Locale, StoreId};
use laravel::db;
use serde::{Deserialize, Serialize};

use crate::storefront::domain::rich_content::clean;

/// Cache version group of banners, links and pages; the front admin writers move it after a committed write.
pub const CONTENT_GROUP: &str = "front.content";
/// Longest a cached copy lives when no write moved its group (direct table edits).
const CONTENT_TTL: Duration = Duration::from_secs(600);

/// The store as pages show it.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, db::FromRow)]
pub struct StoreProfile {
    /// Store id.
    pub id: String,
    /// Name in the page language (the store code when it has none).
    pub name: String,
    /// Description in the page language.
    pub description: String,
    /// Keywords in the page language.
    pub keyword: String,
    /// Logo path.
    pub logo: String,
    /// Icon path (browser tab).
    // WHY default: a profile cached by the previous version has no icon.
    #[serde(default)]
    pub icon: String,
    /// Share image path (`og:image` when a page has none).
    pub og_image: String,
    /// Contact email.
    pub email: String,
    /// Contact phone.
    pub phone: String,
    /// Postal address.
    pub address: String,
    /// Default language code.
    pub language: String,
    /// Default currency code.
    pub currency: String,
}

/// An active language.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct StoreLanguage {
    /// Locale code.
    pub code: String,
    /// Display name.
    pub name: String,
    /// Flag icon path.
    pub icon: String,
    /// Written right to left.
    pub rtl: bool,
}

/// An active banner of the store.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct StoreBanner {
    /// Title.
    pub name: String,
    /// Image path.
    pub image: String,
    /// Target URL.
    pub url: String,
    /// `_self` or `_blank`.
    pub target: String,
    /// Banner type code.
    pub kind: String,
}

/// An active link of the store.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct StoreLink {
    /// Label or translation key.
    pub name: String,
    /// Target URL.
    pub url: String,
    /// `_self` or `_blank`.
    pub target: String,
    /// Link group code.
    pub group: String,
}

/// What every page of a store shows, in one language.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StoreContent {
    /// The store.
    pub profile: StoreProfile,
    /// Banners, by sort.
    pub banners: Vec<StoreBanner>,
    /// Links, by sort.
    pub links: Vec<StoreLink>,
}

/// Active languages, by sort.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn languages() -> laravel::Result<Vec<StoreLanguage>> {
    content_cache::remember(&[LANG_GROUP], "gp247:storefront:languages", CONTENT_TTL, async || {
        db::query!(
            "SELECT code, name, COALESCE(icon, '') AS icon, COALESCE(rtl, 0) = 1 AS rtl
             FROM gp247_admin_language WHERE status = 1 ORDER BY sort, code"
        )
        .select_as::<StoreLanguage>()
        .await
    })
    .await
}

/// Default language of `store` (empty when the store does not exist).
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn store_language(store: &StoreId) -> laravel::Result<String> {
    let key = format!("gp247:storefront:store_language:{}", store.as_str());
    let store = store.as_str().to_string();
    content_cache::remember(&[STORES_GROUP], &key, CONTENT_TTL, async move || {
        let rows = db::table("gp247_admin_store")
            .filter(db::col("id").eq(store.as_str()))
            .pluck::<String>("language")
            .await?;
        Ok(rows.into_iter().next().unwrap_or_default())
    })
    .await
}

/// Profile, banners and links of `store` in `locale`.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn store_content(store: &StoreId, locale: &Locale) -> laravel::Result<StoreContent> {
    let key = format!("gp247:storefront:content:{}:{}", store.as_str(), locale.as_str());
    let (store, lang) = (store.as_str().to_string(), locale.as_str().to_string());
    content_cache::remember(&[STORES_GROUP, CONTENT_GROUP], &key, CONTENT_TTL, async move || {
        load_content(&store, &lang).await
    })
    .await
}

async fn load_content(store: &str, lang: &str) -> laravel::Result<StoreContent> {
    let profile = db::query!(
        "SELECT s.id,
                COALESCE(NULLIF(d.name, ''), s.code, '') AS name,
                COALESCE(d.description, '') AS description,
                COALESCE(d.keyword, '') AS keyword,
                COALESCE(s.logo, '') AS logo, COALESCE(s.icon, '') AS icon, COALESCE(s.og_image, '') AS og_image, COALESCE(s.email, '') AS email,
                COALESCE(s.phone, '') AS phone, COALESCE(s.address, '') AS address,
                s.language, s.currency
         FROM gp247_admin_store s
         LEFT JOIN gp247_admin_store_description d ON d.store_id = s.id AND d.lang = {lang}
         WHERE s.id = {store}"
    )
    .select_as::<StoreProfile>()
    .await?
    .into_iter()
    .next()
    .unwrap_or_default();
    let banners = db::query!(
        "SELECT COALESCE(name, '') AS name, COALESCE(image, '') AS image, COALESCE(url, '') AS url,
                COALESCE(target, '_self') AS target, type AS kind
         FROM gp247_front_banner WHERE store_id = {store} AND status = 1 ORDER BY sort, id"
    )
    .select_as::<StoreBanner>()
    .await?;
    let links = db::query!(
        "SELECT name, COALESCE(url, '') AS url, target, \"group\"
         FROM gp247_front_link
         WHERE store_id = {store} AND status = 1 AND COALESCE(type, '') <> 'collection'
         ORDER BY sort, id"
    )
    .select_as::<StoreLink>()
    .await?;
    Ok(StoreContent {
        profile,
        banners,
        links,
    })
}

/// What the owner wrote for the time the store is in maintenance, in one language.
///
/// AI-DLC: unit storefront · story US-DEP-005
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct MaintenanceTexts {
    /// Page customers read: administrator HTML, already cleaned and safe to print.
    pub content: String,
    /// Reminder administrators read.
    pub note: String,
}

/// Maintenance texts of `store` in `locale` (empty when none were written).
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-DEP-005
pub async fn maintenance_texts(store: &StoreId, locale: &Locale) -> laravel::Result<MaintenanceTexts> {
    let key = format!("gp247:storefront:maintenance:{}:{}", store.as_str(), locale.as_str());
    let (store, lang) = (store.as_str().to_string(), locale.as_str().to_string());
    content_cache::remember(&[STORES_GROUP], &key, CONTENT_TTL, async move || {
        let texts = db::query!(
            "SELECT COALESCE(maintain_content, '') AS content, COALESCE(maintain_note, '') AS note
             FROM gp247_admin_store_description WHERE store_id = {store} AND lang = {lang}"
        )
        .select_one_as::<MaintenanceTexts>()
        .await?
        .unwrap_or_default();
        // WHY cleaned before it is cached: every visitor of a closed store gets this page.
        Ok(MaintenanceTexts {
            content: clean(&texts.content).trim().to_owned(),
            note: texts.note,
        })
    })
    .await
}

/// Moves the content group after a committed write of banners, links or pages, so storefronts read them again. A
/// failure is logged: the write is saved and readers fall back to the cache lifetime.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn content_changed() {
    if let Err(error) = CacheStoreVersion.bump(CONTENT_GROUP).await {
        tracing::warn!(%error, "storefront content cache version could not be moved; pages may show old content");
    }
}

/// An active CMS page of the store, in one language.
///
/// AI-DLC: unit seo · story US-SEO-002
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct StorePage {
    /// Page id.
    pub id: String,
    /// URL alias.
    pub alias: String,
    /// Image path.
    pub image: String,
    /// Title in the language.
    pub title: String,
    /// Description.
    pub description: String,
    /// Keywords.
    pub keyword: String,
    /// Content (administrator HTML).
    pub content: String,
}

/// Longest alias of a page (`gp247_front_page.alias`).
const MAX_ALIAS_LEN: usize = 120;

/// The active page `alias` of `store` in `lang` (the store's own pages only).
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit seo · story US-SEO-002
pub async fn page_by_alias(store: &StoreId, alias: &str, lang: &str) -> laravel::Result<Option<StorePage>> {
    // WHY: the alias is whatever a visitor typed; one longer than the column cannot exist and must not become a
    // cache key.
    if alias.chars().count() > MAX_ALIAS_LEN {
        return Ok(None);
    }
    let key = format!("gp247:storefront:page:{}:{alias}:{lang}", store.as_str());
    let (store, alias, lang) = (store.as_str().to_string(), alias.to_string(), lang.to_string());
    content_cache::remember_found(&[CONTENT_GROUP], &key, CONTENT_TTL, async move || {
        let rows = db::query!(
            "SELECT p.id, p.alias, COALESCE(p.image, '') AS image,
                    COALESCE(d.name, '') AS title, COALESCE(d.description, '') AS description,
                    COALESCE(d.keyword, '') AS keyword, COALESCE(d.content, '') AS content
             FROM gp247_front_page p
             LEFT JOIN gp247_front_page_description d ON d.page_id = p.id AND d.lang = {lang}
             WHERE p.store_id = {store} AND p.alias = {alias} AND p.status = 1
             LIMIT 1"
        )
        .select_as::<StorePage>()
        .await?;
        Ok(rows.into_iter().next())
    })
    .await
}
