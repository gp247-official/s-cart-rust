//! A store's sitemap: planned from the registered sources (counts, languages), written file by file in batches to
//! `storage/app/seo/sitemaps/<store>/v<version>/` and served from there; a file missing for the current version is
//! built on the spot (ADR-seo-sitemap-build). Content shown in several languages repeats per language with
//! `xhtml:link` alternates and an `x-default` in the store's language.
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-store-single-owner-sitemap
// @aidlc-adr ADR-seo-sitemap-build

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::compat_foundation::application::content_cache;
use gp247_core::kernel::StoreId;
use laravel::cache;

use super::config::{FrontSeoConfig, SeoSettings, keys, scheme, settings};
use super::registry::{RegisteredSource, SitemapItem, SitemapQuery, registry};
use super::urls::{localized_url_with, rebase, store_base_url};
use crate::seo::domain::glob::{patterns, to_regex};
use crate::seo::domain::sitemap_plan::{MAX_URLS, Segment, is_flat, page_count, parse_segment};
use crate::seo::domain::xml::{self, UrlEntry};
use crate::storefront::application::cms;

/// How long the count of a source is kept for one sitemap version.
const COUNT_TTL: Duration = Duration::from_secs(600);
/// Rows read per query while writing.
const BATCH: u64 = 1000;
/// Longest the on-demand build of one file may hold its lock.
const BUILD_LOCK: Duration = Duration::from_secs(120);
/// Longest a request waits for another process building the same file.
const BUILD_WAIT: Duration = Duration::from_secs(30);
/// How long a sitemap without the addresses of a source that failed is served before it is written again.
const INCOMPLETE_FOR: Duration = Duration::from_secs(600);
/// File name of the root sitemap.
pub const ROOT_FILE: &str = "sitemap.xml";

/// Cache version group of a store's sitemap.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn group(store: &StoreId) -> String {
    format!("front.sitemap.{}", store.as_str())
}

/// Moves a store's sitemap to a new version (its files are written again) and queues the rebuild. A failure is
/// logged: readers keep the current files.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn changed(store: &StoreId) {
    if let Err(error) = CacheStoreVersion.bump(&group(store)).await {
        tracing::warn!(%error, store = store.as_str(), "sitemap version could not be moved; the old files stay");
        return;
    }
    if let Err(error) = crate::seo::infrastructure::jobs::BuildSitemap::for_store(store)
        .dispatch()
        .await
    {
        tracing::warn!(%error, "sitemap rebuild could not be queued; files are built when requested");
    }
}

/// Moves the sitemap of every store to a new version (the cache screen's action, the rebuild command); returns
/// how many stores.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn bump_all() -> laravel::Result<usize> {
    let stores = laravel::db::query!("SELECT id FROM gp247_admin_store WHERE id <> '0'")
        .select_as::<String>()
        .await?;
    let mut moved = 0;
    for id in &stores {
        if let Ok(store) = StoreId::parse(id) {
            changed(&store).await;
            moved += 1;
        }
    }
    Ok(moved)
}

/// Everything one build needs.
#[derive(Clone)]
struct Plan {
    scheme: FrontSeoConfig,
    base: String,
    /// Languages of the URLs (empty: one language).
    langs: Vec<String>,
    /// Language of `x-default`.
    default_lang: String,
    query: SitemapQuery,
    sources: Vec<(RegisteredSource, u64)>,
    /// A source could not be counted, so its addresses are left out.
    incomplete: bool,
}

impl Plan {
    /// Number of `<url>` entries of the whole sitemap.
    fn total(&self) -> u64 {
        let per_lang = u64::try_from(self.langs.len().max(1)).unwrap_or(1);
        self.sources
            .iter()
            .map(|(source, count)| {
                if source.source.localized() {
                    count.saturating_mul(per_lang)
                } else {
                    *count
                }
            })
            .sum()
    }

    /// Source keys, for parsing child names.
    fn keys(&self) -> Vec<&str> {
        self.sources.iter().map(|(source, _)| source.key.as_str()).collect()
    }

    /// Every child file of the index.
    fn segments(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        for (source, count) in &self.sources {
            let langs: Vec<Option<String>> = if source.source.localized() && !self.langs.is_empty() {
                self.langs.iter().cloned().map(Some).collect()
            } else {
                vec![None]
            };
            for lang in langs {
                for page in 1..=page_count(*count) {
                    out.push(Segment {
                        source: source.key.clone(),
                        lang: lang.clone(),
                        page,
                    });
                }
            }
        }
        out
    }
}

/// Languages the sitemap URLs carry (empty: one language).
async fn url_languages(scheme: &FrontSeoConfig) -> laravel::Result<Vec<String>> {
    if !scheme.lang_in_url {
        return Ok(Vec::new());
    }
    let languages: Vec<String> = cms::languages()
        .await?
        .into_iter()
        .map(|language| language.code)
        .collect();
    Ok(if languages.len() > 1 { languages } else { Vec::new() })
}

/// Whether `name` has the shape of a child file of this store: an enabled source, a language of the URLs and a
/// page number. Decided from memory, so a made-up name never reaches the database.
async fn may_be_child(store: &StoreId, name: &str) -> laravel::Result<bool> {
    let Some(stem) = name.strip_prefix("sitemap-").and_then(|rest| rest.strip_suffix(".xml")) else {
        return Ok(false);
    };
    let sources = enabled_sources(&settings(store).await).await;
    let keys: Vec<&str> = sources.iter().map(|source| source.key.as_str()).collect();
    let langs = url_languages(&scheme()).await?;
    Ok(parse_segment(stem, &keys, &langs).is_some())
}

/// Number of entries of `source`, counted once per sitemap version.
async fn count_of(source: &RegisteredSource, query: &SitemapQuery, version: u64) -> laravel::Result<u64> {
    let key = format!("gp247:seo:sitemap:count:{}:{}", query.store.as_str(), source.key);
    let (source, query) = (source.clone(), query.clone());
    content_cache::remember_at(&[version], &key, COUNT_TTL, async move || {
        source.source.count(&query).await
    })
    .await
}

/// The plan of `store` for sitemap `version`.
async fn plan(store: &StoreId, version: u64) -> laravel::Result<Plan> {
    let settings = settings(store).await;
    let scheme = scheme();
    let langs = url_languages(&scheme).await?;
    let store_language = cms::store_language(store).await.unwrap_or_default();
    let default_lang = if langs.contains(&store_language) {
        store_language
    } else {
        langs.first().cloned().unwrap_or_default()
    };
    let query = SitemapQuery {
        store: store.clone(),
        excluded: patterns(&settings.text(keys::SITEMAP_EXCLUDE))
            .iter()
            .filter_map(|p| to_regex(p))
            .collect(),
    };
    let mut sources = Vec::new();
    let mut incomplete = false;
    for source in enabled_sources(&settings).await {
        let count = match count_of(&source, &query, version).await {
            Ok(count) => count,
            Err(error) => {
                // WHY: one failing source (a plugin's) must not take the whole sitemap down.
                laravel::report(error);
                incomplete = true;
                continue;
            }
        };
        sources.push((source, count));
    }
    Ok(Plan {
        base: store_base_url(store).await?,
        scheme,
        langs,
        default_lang,
        query,
        sources,
        incomplete,
    })
}

/// Sources the store keeps on.
async fn enabled_sources(settings: &SeoSettings) -> Vec<RegisteredSource> {
    registry()
        .await
        .sitemap_sources()
        .iter()
        .filter(|source| settings.on_unless_zero(&source.toggle_key))
        .cloned()
        .collect()
}

/// Directory of a store's sitemap files at `version`.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn directory(store: &StoreId, version: u64) -> PathBuf {
    let root = PathBuf::from(scheme().sitemap_storage);
    let root = if root.is_absolute() {
        root
    } else {
        laravel::config().app.base_path.join(root)
    };
    root.join(store.as_str()).join(format!("v{version}"))
}

/// The note beside `path` that says some addresses are missing from it.
fn incomplete_note(path: &Path) -> PathBuf {
    path.with_extension("xml.incomplete")
}

/// Whether `path` is there to be served: written, and not a while ago without the addresses of a source that failed.
async fn ready(path: &Path) -> bool {
    if !tokio::fs::try_exists(path).await.unwrap_or(false) {
        return false;
    }
    match tokio::fs::metadata(incomplete_note(path))
        .await
        .and_then(|note| note.modified())
    {
        Ok(since) => since.elapsed().is_ok_and(|age| age < INCOMPLETE_FOR),
        Err(_) => true,
    }
}

/// Notes beside `path` whether it is complete.
async fn note(path: &Path, complete: bool) -> laravel::Result<()> {
    let note = incomplete_note(path);
    if !complete {
        tokio::fs::write(&note, "").await?;
    } else if tokio::fs::try_exists(&note).await? {
        tokio::fs::remove_file(&note).await?;
    }
    Ok(())
}

/// Path of `file` (`sitemap.xml` or `sitemap-<segment>.xml`) for the current version, built when missing; `None`
/// when the file does not exist in this store's sitemap.
///
/// # Errors
///
/// Database, cache or disk failures.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn file(store: &StoreId, name: &str) -> laravel::Result<Option<PathBuf>> {
    let version = CacheStoreVersion.current(&group(store)).await.unwrap_or_default();
    let path = directory(store, version).join(name);
    if ready(&path).await {
        return Ok(Some(path));
    }
    if name != ROOT_FILE && !may_be_child(store, name).await? {
        return Ok(None);
    }
    let lock_name = format!("gp247:seo:sitemap:{}:{version}:{name}", store.as_str());
    let store = store.clone();
    let name = name.to_string();
    let built = cache::lock(&lock_name, BUILD_LOCK)?
        .block(BUILD_WAIT)
        .get(async move || build_file(&store, version, &name).await)
        .await?;
    Ok(built)
}

/// Builds one file (unless another process did meanwhile).
async fn build_file(store: &StoreId, version: u64, name: &str) -> laravel::Result<Option<PathBuf>> {
    let path = directory(store, version).join(name);
    if ready(&path).await {
        return Ok(Some(path));
    }
    let plan = plan(store, version).await?;
    if name == ROOT_FILE {
        write_root(&plan, &path).await?;
        return Ok(Some(path));
    }
    let Some(stem) = name.strip_prefix("sitemap-").and_then(|rest| rest.strip_suffix(".xml")) else {
        return Ok(None);
    };
    if is_flat(plan.total()) {
        return Ok(None);
    }
    let Some(segment) = parse_segment(stem, &plan.keys(), &plan.langs) else {
        return Ok(None);
    };
    if !plan.segments().contains(&segment) {
        return Ok(None);
    }
    write_segment(&plan, &segment, &path).await?;
    Ok(Some(path))
}

/// Writes every file of the current version and removes older versions (the background job).
///
/// # Errors
///
/// Database, cache or disk failures.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn build_all(store: &StoreId) -> laravel::Result<()> {
    let version = CacheStoreVersion.current(&group(store)).await.unwrap_or_default();
    let dir = directory(store, version);
    let plan = plan(store, version).await?;
    write_root(&plan, &dir.join(ROOT_FILE)).await?;
    if !is_flat(plan.total()) {
        for segment in plan.segments() {
            let path = dir.join(format!("sitemap-{}.xml", segment.name()));
            write_segment(&plan, &segment, &path).await?;
        }
    }
    remove_older_versions(store, version).await;
    Ok(())
}

/// Deletes the directories of earlier versions (derived files, rebuilt on demand). A directory of a later version
/// — written while this build ran — is left alone.
async fn remove_older_versions(store: &StoreId, keep: u64) {
    let Some(parent) = directory(store, keep).parent().map(Path::to_path_buf) else {
        return;
    };
    let Ok(mut entries) = tokio::fs::read_dir(&parent).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        let older = name
            .strip_prefix('v')
            .and_then(|version| version.parse::<u64>().ok())
            .is_some_and(|version| version < keep);
        if older && let Err(error) = tokio::fs::remove_dir_all(entry.path()).await {
            tracing::warn!(%error, dir = %entry.path().display(), "old sitemap version could not be removed");
        }
    }
}

/// Writes the root file: the whole sitemap when it fits, else the index. A source that fails is left out and tried again
/// after a while; when nothing else is left to list, the failure is the answer.
async fn write_root(plan: &Plan, path: &Path) -> laravel::Result<()> {
    if !is_flat(plan.total()) {
        let locs: Vec<String> = plan
            .segments()
            .iter()
            .map(|segment| format!("{}/sitemap-{}.xml", plan.base.trim_end_matches('/'), segment.name()))
            .collect();
        write_atomically(path, vec![xml::sitemap_index(&locs)]).await?;
        return note(path, !plan.incomplete).await;
    }
    let mut writer = ChunkWriter::start(path, xml::urlset_open(!plan.langs.is_empty())).await?;
    let empty = writer.length().await?;
    let mut failure = None;
    for (source, count) in &plan.sources {
        let targets: Vec<Option<String>> = targets(plan, source);
        let before = writer.length().await?;
        match emit_range(plan, source, 0, *count, &targets, &mut writer).await {
            Ok(()) => {}
            Err(error) => {
                // WHY: one failing source (a plugin's) must not take the addresses of the others away.
                writer.back_to(before).await?;
                if let Some(earlier) = failure.replace(error) {
                    laravel::report(earlier);
                }
            }
        }
    }
    let complete = failure.is_none() && !plan.incomplete;
    if !complete && writer.length().await? == empty {
        writer.abandon().await;
        return Err(failure.unwrap_or_else(|| laravel::Error::msg("no source of the sitemap could be read")));
    }
    if let Some(error) = failure {
        laravel::report(error);
    }
    writer.finish(xml::URLSET_CLOSE).await?;
    note(path, complete).await
}

/// Writes one child file.
async fn write_segment(plan: &Plan, segment: &Segment, path: &Path) -> laravel::Result<()> {
    let Some((source, _)) = plan.sources.iter().find(|(source, _)| source.key == segment.source) else {
        return Ok(());
    };
    let mut writer = ChunkWriter::start(path, xml::urlset_open(!plan.langs.is_empty())).await?;
    let emitted = emit_range(
        plan,
        source,
        segment.offset(),
        MAX_URLS,
        std::slice::from_ref(&segment.lang),
        &mut writer,
    )
    .await;
    if let Err(error) = emitted {
        writer.abandon().await;
        return Err(error);
    }
    writer.finish(xml::URLSET_CLOSE).await
}

/// Languages a source's items are written in, in the flat file.
fn targets(plan: &Plan, source: &RegisteredSource) -> Vec<Option<String>> {
    if source.source.localized() && !plan.langs.is_empty() {
        plan.langs.iter().cloned().map(Some).collect()
    } else {
        vec![None]
    }
}

/// Writes up to `limit` items of `source` from `skip`, each in every language of `targets`.
async fn emit_range(
    plan: &Plan,
    source: &RegisteredSource,
    skip: u64,
    limit: u64,
    targets: &[Option<String>],
    writer: &mut ChunkWriter,
) -> laravel::Result<()> {
    let mut after: Option<String> = None;
    let mut written = 0;
    while written < limit {
        let size = BATCH.min(limit - written);
        // WHY: a failing batch ends the source — half of its addresses served as all of them would hide pages from search
        // engines until the next change.
        let items = source.source.batch(&plan.query, after.as_deref(), skip, size).await?;
        let Some(last) = items.last() else {
            break;
        };
        after = Some(last.key.clone());
        written += u64::try_from(items.len()).unwrap_or(u64::MAX);
        let mut chunk = String::new();
        for item in &items {
            for lang in targets {
                if let Some(entry) = entry(plan, item, lang.as_deref()) {
                    chunk.push_str(&xml::url(&entry));
                }
            }
        }
        writer.write(chunk).await?;
        if u64::try_from(items.len()).unwrap_or(0) < size {
            break;
        }
    }
    Ok(())
}

/// The `<url>` of `item` in `lang` (`None` for the home page outside the default language).
fn entry(plan: &Plan, item: &SitemapItem, lang: Option<&str>) -> Option<UrlEntry> {
    let base = |url: &str| rebase(url, &plan.base);
    let is_home = item.alias.is_empty() && item.localized;
    if is_home && lang.is_some_and(|code| code != plan.default_lang) {
        return None;
    }
    let loc = if item.localized {
        base(&localized_url_with(&plan.scheme, &item.url, lang, item.suffixed))
    } else {
        item.url.clone()
    };
    let alternates = match (item.localized && !is_home, lang) {
        (true, Some(_)) => {
            let mut out: Vec<(String, String)> = plan
                .langs
                .iter()
                .map(|code| {
                    (
                        code.clone(),
                        base(&localized_url_with(&plan.scheme, &item.url, Some(code), item.suffixed)),
                    )
                })
                .collect();
            out.push((
                "x-default".to_string(),
                base(&localized_url_with(
                    &plan.scheme,
                    &item.url,
                    Some(&plan.default_lang),
                    item.suffixed,
                )),
            ));
            out
        }
        _ => Vec::new(),
    };
    Some(UrlEntry {
        loc,
        lastmod: item.lastmod.as_deref().and_then(xml::lastmod),
        changefreq: item.changefreq.as_deref().and_then(xml::changefreq),
        priority: item.priority.as_deref().and_then(xml::priority),
        alternates,
    })
}

/// Appends chunks to a temporary file, then moves it into place (readers never see a partial file).
struct ChunkWriter {
    temp: PathBuf,
    target: PathBuf,
}

impl ChunkWriter {
    /// Starts `target` with `header`.
    async fn start(target: &Path, header: String) -> laravel::Result<Self> {
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let temp = target.with_extension(format!("xml.{}.tmp", laravel::str::random(8)));
        tokio::fs::write(&temp, header).await?;
        Ok(Self {
            temp,
            target: target.to_path_buf(),
        })
    }

    /// Appends `chunk`.
    async fn write(&mut self, chunk: String) -> laravel::Result<()> {
        if chunk.is_empty() {
            return Ok(());
        }
        let temp = self.temp.clone();
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            let mut file = std::fs::OpenOptions::new().append(true).open(temp)?;
            file.write_all(chunk.as_bytes())
        })
        .await
        .map_err(|error| laravel::Error::msg(format!("sitemap writer stopped: {error}")))??;
        Ok(())
    }

    /// How much is written.
    async fn length(&self) -> laravel::Result<u64> {
        Ok(tokio::fs::metadata(&self.temp).await?.len())
    }

    /// Forgets what was written after `length`.
    async fn back_to(&mut self, length: u64) -> laravel::Result<()> {
        let file = tokio::fs::OpenOptions::new().write(true).open(&self.temp).await?;
        file.set_len(length).await?;
        Ok(())
    }

    /// Drops the unfinished file (the target is never written).
    async fn abandon(self) {
        if let Err(error) = tokio::fs::remove_file(&self.temp).await {
            tracing::warn!(%error, file = %self.temp.display(), "unfinished sitemap file could not be removed");
        }
    }

    /// Appends `footer` and moves the file into place.
    async fn finish(mut self, footer: &str) -> laravel::Result<()> {
        self.write(footer.to_string()).await?;
        tokio::fs::rename(&self.temp, &self.target).await?;
        Ok(())
    }
}

/// Writes `parts` to `path` through a temporary file.
async fn write_atomically(path: &Path, parts: Vec<String>) -> laravel::Result<()> {
    let mut writer = ChunkWriter::start(path, String::new()).await?;
    for part in parts {
        writer.write(part).await?;
    }
    writer.finish("").await
}
