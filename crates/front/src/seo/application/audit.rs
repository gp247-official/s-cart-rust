//! The SEO check of a store (PHP `SeoAudit`): thirteen fixed checks over the content types that declared their
//! records, the redirects, the 404 log and the store's settings; the result is kept for a week for the screen, the
//! admin alert and the doctor. A run reads only — except "clean", which removes SEO rows whose content is gone.
// @aidlc-unit seo
// @aidlc-story US-SEO-audit
// @aidlc-story US-SEO-health-alert
// @aidlc-adr ADR-seo-audit-and-health

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::kernel::StoreId;
use laravel::cache;
use laravel::db::{self, AssertSqlSafe, col};
use laravel::prelude::*;

use super::config::{SeoSettings, keys, settings};
use super::registry::{ContentSource, ContentType, registry};
use super::urls::store_base_url;
use crate::seo::domain::audit::{
    AuditRun, Code, Example, Finding, KEEP_DAYS, MAX_EXAMPLES, RECENT_404_DAYS, TIME_BUDGET_SECONDS, bare_host,
    redirect_loops,
};
use crate::seo::domain::robots_txt::{blocks_whole_site, default_text};
use crate::seo::domain::verification::is_token;
use crate::storefront::application::cms;

/// Rows read at most by the checks that compare values in memory.
const SCAN_LIMIT: u64 = 20_000;
/// Orphan rows removed per statement.
const DELETE_CHUNK: usize = 1000;

/// Cache key of a store's last run.
fn cache_key(store: &StoreId) -> String {
    format!("gp247:seo:audit:{}", store.as_str())
}

/// The last run of `store`, when one is kept.
///
/// AI-DLC: unit seo · story US-SEO-health-alert
pub async fn latest(store: &StoreId) -> Option<AuditRun> {
    cache::get::<AuditRun>(&cache_key(store)).await.ok().flatten()
}

/// A content row of a check.
#[derive(Debug, db::FromRow)]
struct ContentRow {
    id: String,
    label: Option<String>,
    extra: Option<String>,
}

/// What every check of one run shares.
struct Run<'a> {
    store: &'a StoreId,
    lang: String,
    settings: SeoSettings,
    kinds: Vec<(ContentType, ContentSource)>,
    /// A scan stopped at [`SCAN_LIMIT`], so contents beyond it were not looked at.
    truncated: AtomicBool,
}

impl Run<'_> {
    /// Notes a scan that read `rows` rows; one that hit the limit makes the run incomplete.
    fn scanned(&self, rows: usize) {
        if u64::try_from(rows).unwrap_or(u64::MAX) >= SCAN_LIMIT {
            self.truncated.store(true, Ordering::Relaxed);
        }
    }
}

/// A code's count and examples.
type Outcome = (u64, Vec<Example>);

/// Runs every check for `store` (stopping when the time budget is spent) and keeps the result for a week.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub async fn run(store: &StoreId) -> laravel::Result<AuditRun> {
    let lang = cms::store_language(store).await.unwrap_or_default();
    let lang = if is_lang(&lang) { lang } else { "en".to_string() };
    let kinds = readable_kinds().await?;
    let run = Run {
        store,
        lang,
        settings: settings(store).await,
        kinds,
        truncated: AtomicBool::new(false),
    };
    let started = Instant::now();
    let mut findings = Vec::new();
    let mut complete = true;
    for code in Code::ALL {
        if started.elapsed().as_secs() >= TIME_BUDGET_SECONDS {
            complete = false;
            break;
        }
        let (count, mut examples) = match check(&run, code).await {
            Ok(outcome) => outcome,
            Err(error) => {
                // WHY: one failing check must not hide what the others find; the result is marked partial.
                laravel::report(error);
                complete = false;
                continue;
            }
        };
        if count > 0 {
            examples.truncate(MAX_EXAMPLES);
            findings.push(Finding {
                code,
                level: code.level(),
                count,
                examples,
            });
        }
    }
    let result = AuditRun {
        store_id: store.as_str().to_string(),
        checked_at: laravel::now().to_string(),
        complete: complete && !run.truncated.load(Ordering::Relaxed),
        findings,
    };
    let keep = i64::try_from(KEEP_DAYS).unwrap_or(7);
    cache::put(&cache_key(store), &result, keep.days()).await?;
    Ok(result)
}

/// Content types whose records can be read: a type declared with tables the database does not have (a plugin not
/// installed completely) is logged and left out.
async fn readable_kinds() -> laravel::Result<Vec<(ContentType, ContentSource)>> {
    let mut kinds = Vec::new();
    for kind in registry().await.content_types() {
        let Some(source) = kind.source.clone() else {
            continue;
        };
        let (table, texts) = (source.table, source.description_table.unwrap_or(source.table));
        let exists = db::query!("SELECT to_regclass({table}) IS NOT NULL AND to_regclass({texts}) IS NOT NULL")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if exists {
            kinds.push((kind.clone(), source));
        } else {
            tracing::warn!(kind = %kind.key, table, "seo content type declares a table that does not exist; skipped");
        }
    }
    Ok(kinds)
}

/// Whether `lang` is a plain language code (it is written into SQL of the checks).
fn is_lang(lang: &str) -> bool {
    !lang.is_empty()
        && lang.len() <= 10
        && lang
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// One check.
async fn check(run: &Run<'_>, code: Code) -> laravel::Result<Outcome> {
    match code {
        Code::RobotsBlocksSite => Ok(robots_blocks_site(run)),
        Code::ContentNoindex => content_check(run, ContentCheck::Noindex).await,
        Code::RedirectLoop => redirect_loop(run.store).await,
        Code::RedirectToMissing => redirect_to_missing(run).await,
        Code::CanonicalOffsite => canonical_offsite(run).await,
        Code::MissingDescription => content_check(run, ContentCheck::MissingDescription).await,
        Code::DuplicateTitle => duplicate_title(run).await,
        Code::RedirectChain => redirect_chain(run.store).await,
        Code::SitemapAllOff => Ok(flag(sitemap_all_off(&run.settings))),
        Code::StoreMissingDescription => Ok(flag(store_fact(run, "description").await?.trim().is_empty())),
        Code::StoreMissingOgImage => Ok(flag(store_fact(run, "og_image").await?.trim().is_empty())),
        Code::NoSearchVerification => Ok(flag(!is_token(&run.settings.text(keys::VERIFY_GOOGLE)))),
        Code::OrphanSeoRows => orphans(run)
            .await
            .map(|ids| (u64::try_from(ids.len()).unwrap_or(u64::MAX), Vec::new())),
    }
}

/// A yes / no finding.
fn flag(found: bool) -> Outcome {
    (u64::from(found), Vec::new())
}

/// robots.txt keeps every crawler out of the whole site.
fn robots_blocks_site(run: &Run<'_>) -> Outcome {
    let admin_prefix = laravel::config().section::<CoreConfig>().admin_prefix.clone();
    let text = run
        .settings
        .get(keys::ROBOTS_TXT)
        .filter(|text| !text.trim().is_empty())
        .map_or_else(|| default_text(&admin_prefix), str::to_string);
    flag(blocks_whole_site(&text))
}

/// Products and categories are both switched off in the sitemap.
fn sitemap_all_off(settings: &SeoSettings) -> bool {
    !settings.on_unless_zero("seo.sitemap_include_products")
        && !settings.on_unless_zero("seo.sitemap_include_categories")
}

/// A value of the store: its description in the store's language, or its share image.
async fn store_fact(run: &Run<'_>, what: &str) -> laravel::Result<String> {
    let (store, lang) = (run.store.as_str(), run.lang.as_str());
    let rows = if what == "og_image" {
        db::query!("SELECT COALESCE(og_image, '') FROM gp247_admin_store WHERE id = {store}")
            .select_as::<String>()
            .await?
    } else {
        db::query!(
            "SELECT COALESCE(description, '') FROM gp247_admin_store_description
             WHERE store_id = {store} AND lang = {lang}"
        )
        .select_as::<String>()
        .await?
    };
    Ok(rows.into_iter().next().unwrap_or_default())
}

/// Which content rows a content check looks for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ContentCheck {
    Noindex,
    MissingDescription,
}

/// SQL of the content's name: its own column or its text in the store's language.
fn name_sql(source: &ContentSource, lang: &str) -> String {
    let table = source.table;
    match source.description_table {
        Some(texts) => format!(
            "(SELECT d.{name} FROM {texts} d WHERE d.{fk}::text = {table}.id::text AND d.lang = '{lang}' LIMIT 1)",
            name = source.name_column,
            fk = source.foreign_key,
        ),
        None => format!("{table}.{}", source.name_column),
    }
}

/// SQL of a column of the content's SEO text in the store's language.
fn seo_text_sql(kind: &str, table: &str, lang: &str, column: &str) -> String {
    format!(
        "(SELECT sd.{column} FROM gp247_front_seo_meta m
          JOIN gp247_front_seo_meta_description sd ON sd.seo_meta_id = m.id AND sd.lang = '{lang}'
          WHERE m.type = '{kind}' AND m.content_id = {table}.id::text LIMIT 1)"
    )
}

/// Active contents of `source` in the run's store.
fn active_contents(run: &Run<'_>, source: &ContentSource) -> db::Builder {
    db::table(source.table).filter(col("store_id").eq(run.store.as_str().to_string()) & col("status").eq(1))
}

/// `query` reading each content of `table` as a [`ContentRow`], in a stable order (so a limited scan looks at the
/// same contents every time). `label` and `extra` are SQL expressions.
fn content_rows(query: db::Builder, table: &str, label: String, extra: String) -> db::Builder {
    // gp247-sql-safe: the table comes from the SEO registry, checked `[a-z0-9_]` when the application starts.
    let id = db::raw!(AssertSqlSafe(format!("{table}.id::text")));
    // gp247-sql-safe: callers build the expression from registry identifiers and a language checked by `is_lang`.
    let label = db::raw!(AssertSqlSafe(label));
    // gp247-sql-safe: as the label.
    let extra = db::raw!(AssertSqlSafe(extra));
    query
        .select([id.alias("id"), label.alias("label"), extra.alias("extra")])
        .order_by(col("id").asc())
}

/// Edit link of a content (admin path), empty when the type has none.
fn edit_url(source: &ContentSource, id: &str) -> String {
    source
        .edit_path
        .map(|path| path.replace("{id}", id))
        .unwrap_or_default()
}

/// Counts and lists the active contents matching `what`, over every content type with records.
async fn content_check(run: &Run<'_>, what: ContentCheck) -> laravel::Result<Outcome> {
    let mut total = 0;
    let mut examples = Vec::new();
    for (kind, source) in &run.kinds {
        let (table, key, lang) = (source.table, kind.key.as_str(), run.lang.as_str());
        let condition = match what {
            ContentCheck::Noindex => format!(
                "EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                         WHERE m.type = '{key}' AND m.noindex = 1 AND m.content_id = {table}.id::text)"
            ),
            ContentCheck::MissingDescription => {
                let own = match (source.description_table, source.description_column) {
                    (Some(texts), Some(column)) => format!(
                        " AND NOT EXISTS (SELECT 1 FROM {texts} d WHERE d.{fk}::text = {table}.id::text
                                          AND d.lang = '{lang}' AND TRIM(COALESCE(d.{column}, '')) <> '')",
                        fk = source.foreign_key,
                    ),
                    (None, Some(column)) => format!(" AND TRIM(COALESCE({table}.{column}, '')) = ''"),
                    _ => String::new(),
                };
                format!(
                    "TRIM(COALESCE({seo}, '')) = ''{own}",
                    seo = seo_text_sql(key, table, lang, "description")
                )
            }
        };
        // gp247-sql-safe: names come from the SEO registry (checked at start), the language is checked by `is_lang`.
        let matching = active_contents(run, source).filter(db::raw!(AssertSqlSafe(condition)));
        total += matching.clone().count().await?;
        if examples.len() < MAX_EXAMPLES {
            let rows = content_rows(matching, table, name_sql(source, lang), "NULL::text".to_string())
                .limit(u64::try_from(MAX_EXAMPLES - examples.len()).unwrap_or(1))
                .get::<ContentRow>()
                .await?;
            examples.extend(rows.into_iter().map(|row| example(kind, source, row)));
        }
    }
    Ok((total, examples))
}

/// An example of a content finding.
fn example(kind: &ContentType, source: &ContentSource, row: ContentRow) -> Example {
    Example {
        kind: kind.key.clone(),
        url: edit_url(source, &row.id),
        label: row.label.unwrap_or_default().chars().take(255).collect(),
        id: row.id,
        note: row.extra,
    }
}

/// Canonical URLs pointing at another host than the store's.
async fn canonical_offsite(run: &Run<'_>) -> laravel::Result<Outcome> {
    let host = bare_host(&store_base_url(run.store).await?);
    if host.is_empty() {
        return Ok((0, Vec::new()));
    }
    let mut found = Vec::new();
    for (kind, source) in &run.kinds {
        let (table, key, lang) = (source.table, kind.key.as_str(), run.lang.as_str());
        let canonical = seo_text_sql(key, table, lang, "canonical");
        let own_canonical = format!("TRIM(COALESCE({canonical}, '')) <> ''");
        // gp247-sql-safe: names come from the SEO registry (checked at start), the language is checked by `is_lang`.
        let matching = active_contents(run, source).filter(db::raw!(AssertSqlSafe(own_canonical)));
        let rows = content_rows(matching, table, name_sql(source, lang), canonical)
            .limit(SCAN_LIMIT)
            .get::<ContentRow>()
            .await?;
        run.scanned(rows.len());
        for row in rows {
            let other = bare_host(row.extra.as_deref().unwrap_or_default());
            if !other.is_empty() && other != host {
                found.push(example(kind, source, row));
            }
        }
    }
    Ok((u64::try_from(found.len()).unwrap_or(u64::MAX), found))
}

/// Active contents of one type sharing a title (their SEO title, else their name).
async fn duplicate_title(run: &Run<'_>) -> laravel::Result<Outcome> {
    let mut total = 0;
    let mut examples = Vec::new();
    for (kind, source) in &run.kinds {
        let (table, key, lang) = (source.table, kind.key.as_str(), run.lang.as_str());
        let title = format!(
            "COALESCE(NULLIF(TRIM({seo}), ''), {name})",
            seo = seo_text_sql(key, table, lang, "title"),
            name = name_sql(source, lang)
        );
        let rows = content_rows(active_contents(run, source), table, title, "NULL::text".to_string())
            .limit(SCAN_LIMIT)
            .get::<ContentRow>()
            .await?;
        run.scanned(rows.len());
        let mut by_title: BTreeMap<String, Vec<ContentRow>> = BTreeMap::new();
        for row in rows {
            let title = row.label.clone().unwrap_or_default().trim().to_string();
            if !title.is_empty() {
                by_title.entry(title).or_default().push(row);
            }
        }
        for (_, group) in by_title.into_iter().filter(|(_, group)| group.len() > 1) {
            total += u64::try_from(group.len()).unwrap_or(u64::MAX);
            examples.extend(group.into_iter().map(|row| example(kind, source, row)));
        }
    }
    Ok((total, examples))
}

/// A redirect row of a check.
#[derive(Debug, Clone, db::FromRow)]
struct RedirectRow {
    id: i64,
    from: String,
    to: String,
    note: Option<String>,
}

/// An example of a redirect finding.
fn redirect_example(row: RedirectRow) -> Example {
    Example {
        kind: "redirect".to_string(),
        id: row.id.to_string(),
        label: format!("{} → {}", row.from, row.to).chars().take(255).collect(),
        url: format!("seo_redirect?edit={}", row.id),
        note: row.note,
    }
}

/// Active redirects leading to another active redirect.
async fn redirect_chain(store: &StoreId) -> laravel::Result<Outcome> {
    let store = store.as_str();
    let rows = db::query!(
        "SELECT r1.id::int8 AS id, r1.\"from\", r1.\"to\", NULL::text AS note
         FROM gp247_front_redirects r1
         JOIN gp247_front_redirects r2 ON r2.\"from\" = r1.\"to\" AND r2.store_id = r1.store_id
         WHERE r1.store_id = {store} AND r1.status = 1 AND r2.status = 1 AND r1.id <> r2.id
         ORDER BY r1.id"
    )
    .select_as::<RedirectRow>()
    .await?;
    let count = u64::try_from(rows.len()).unwrap_or(u64::MAX);
    Ok((count, rows.into_iter().map(redirect_example).collect()))
}

/// Active redirects forming a loop (each loop once).
async fn redirect_loop(store: &StoreId) -> laravel::Result<Outcome> {
    let store = store.as_str();
    let limit = i64::try_from(SCAN_LIMIT).unwrap_or(i64::MAX);
    let rows = db::query!(
        "SELECT id::int8 AS id, \"from\", \"to\", NULL::text AS note FROM gp247_front_redirects
         WHERE store_id = {store} AND status = 1 ORDER BY id LIMIT {limit}"
    )
    .select_as::<RedirectRow>()
    .await?;
    let map: HashMap<String, String> = rows.iter().map(|row| (row.from.clone(), row.to.clone())).collect();
    let loops = redirect_loops(&map);
    let examples = loops
        .iter()
        .filter_map(|members| rows.iter().find(|row| members.first() == Some(&row.from)).cloned())
        .map(redirect_example)
        .collect();
    Ok((u64::try_from(loops.len()).unwrap_or(u64::MAX), examples))
}

/// Active redirects whose target answered 404 in the last days (only while the 404 log is on).
async fn redirect_to_missing(run: &Run<'_>) -> laravel::Result<Outcome> {
    if !run.settings.on_when_one(keys::LOG_404) {
        return Ok((0, Vec::new()));
    }
    let (store, days) = (run.store.as_str(), RECENT_404_DAYS);
    let rows = db::query!(
        "SELECT r.id::int8 AS id, r.\"from\", r.\"to\", to_char(n.last_seen_at, 'YYYY-MM-DD HH24:MI') AS note
         FROM gp247_front_redirects r
         JOIN gp247_front_not_found_log n ON n.path = r.\"to\" AND n.store_id = r.store_id
         WHERE r.store_id = {store} AND r.status = 1
           AND n.last_seen_at >= CURRENT_TIMESTAMP - make_interval(days => {days})
         ORDER BY n.last_seen_at DESC"
    )
    .select_as::<RedirectRow>()
    .await?;
    let count = u64::try_from(rows.len()).unwrap_or(u64::MAX);
    Ok((count, rows.into_iter().map(redirect_example).collect()))
}

/// Ids of SEO rows whose content no longer exists, per content type with records.
async fn orphans(run: &Run<'_>) -> laravel::Result<Vec<i64>> {
    let mut ids = Vec::new();
    for (kind, source) in &run.kinds {
        let table = source.table;
        let missing =
            format!("NOT EXISTS (SELECT 1 FROM {table} x WHERE x.id::text = gp247_front_seo_meta.content_id)");
        // gp247-sql-safe: the table name comes from the SEO registry, checked when the application starts.
        let missing = db::raw!(AssertSqlSafe(missing));
        let found = db::table("gp247_front_seo_meta")
            .filter(col("type").eq(kind.key.clone()) & missing)
            .limit(SCAN_LIMIT)
            .pluck::<i64>("id")
            .await?;
        ids.extend(found);
    }
    Ok(ids)
}

/// Removes SEO rows whose content is gone (every store: the rows carry no store) and returns how many.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub async fn clean_orphans(store: &StoreId) -> laravel::Result<u64> {
    let kinds = readable_kinds().await?;
    let run = Run {
        store,
        lang: "en".to_string(),
        settings: SeoSettings::default(),
        kinds,
        truncated: AtomicBool::new(false),
    };
    let ids = orphans(&run).await?;
    let mut removed = 0;
    for chunk in ids.chunks(DELETE_CHUNK) {
        let chunk = chunk.to_vec();
        db::query!("DELETE FROM gp247_front_seo_meta_description WHERE seo_meta_id IN ({...chunk})")
            .delete()
            .await?;
        removed += db::query!("DELETE FROM gp247_front_seo_meta WHERE id IN ({...chunk})")
            .delete()
            .await?;
    }
    if removed > 0 {
        super::content_meta::changed().await;
    }
    Ok(removed)
}
