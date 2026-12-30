//! Notices for administrators (`gp247_admin_notice`, S-Cart PHP `gp247_notice_add`, `NoticeList`): telling whoever may
//! open the record concerned, and what each administrator reads, marks and deletes among their own.
//!
//! A crate declares the kinds of records it tells about ([`notice_kind`]) and calls [`notify`]; who hears of it follows
//! from who may open the record's screen, so no caller chooses recipients.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use laravel::config::Config;
use laravel::db::{self, col, values};
use laravel::event::Event;
use laravel::pagination::Paginator;

use super::translator::Translator;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::domain::notice::{MIN_KEEP_DAYS, NoticeText, READ, UNREAD, record_id, searchable};
use crate::admin_shell::infrastructure::models::{ACTIVE_STATUS, AdminUser};
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::rbac::application::access::AdminAccess;

/// Table of the rows, one for each administrator told.
const TABLE: &str = "gp247_admin_notice";
/// Rows the bell shows.
pub const LATEST: u64 = 10;
/// Rows of a page of the screen.
pub const PER_PAGE: u64 = 20;
/// Rows removed per statement, so a long backlog never holds one long lock.
pub const PRUNE_BATCH: i64 = 5_000;
/// Words of a keyword that are searched; the others are left out.
const MAX_WORDS: usize = 8;
/// Stands for the record in the path of a kind.
const ID: &str = "{id}";

/// Future telling whether a record is there.
pub type FoundFuture = Pin<Box<dyn Future<Output = laravel::Result<bool>> + Send>>;

/// A kind of record administrators are told about.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[derive(Clone)]
pub struct NoticeKind {
    /// Unique key, kept in the rows (`Order`).
    pub key: &'static str,
    /// Translation key of the name.
    pub label: &'static str,
    /// Admin path a notice leads to; `{id}` stands for the record (`order/detail/{id}`). Whoever may open it is told.
    pub path: &'static str,
    /// Whether the admin area shows the record. Nobody is told of one it does not, and an old notice then leads to the
    /// list of notices.
    pub found: fn(String) -> FoundFuture,
}

impl NoticeKind {
    /// A kind leading to the screen `path`, which is always there.
    pub fn screen(key: &'static str, label: &'static str, path: &'static str) -> Self {
        Self {
            key,
            label,
            path,
            found: |_| Box::pin(async { Ok(true) }),
        }
    }

    /// Admin path of the record `id`.
    pub fn path_of(&self, id: &str) -> String {
        self.path.replace(ID, id)
    }
}

/// Kinds declared by every crate.
#[derive(Clone, Default)]
pub struct NoticeKinds(Arc<Vec<NoticeKind>>);

impl NoticeKinds {
    /// The kinds; of two with one key the later declared counts.
    pub fn list(&self) -> Vec<NoticeKind> {
        let mut kinds: Vec<NoticeKind> = Vec::new();
        for kind in self.0.iter() {
            kinds.retain(|known| known.key != kind.key);
            kinds.push(kind.clone());
        }
        kinds
    }

    /// The kind `key`.
    pub fn get(&self, key: &str) -> Option<NoticeKind> {
        self.0.iter().rev().find(|kind| kind.key == key).cloned()
    }
}

/// Declares `kind`; call it in a provider's `config` hook.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub fn notice_kind(config: &mut Config, kind: NoticeKind) {
    let mut kinds = config.get::<NoticeKinds>().cloned().unwrap_or_default();
    Arc::make_mut(&mut kinds.0).push(kind);
    config.set(kinds);
}

/// Something to tell administrators.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[derive(Debug, Clone, Event)]
pub struct Notice {
    /// Key of a declared kind.
    pub kind: String,
    /// Record concerned.
    pub id: String,
    /// What to say; its values are shown as text to everybody told, so never a secret.
    pub text: NoticeText,
    /// Administrator who did it, who is not told.
    pub author: Option<String>,
}

/// Tells whoever may open the record of `notice`, in the background: the caller neither waits for it nor fails with it.
/// Inside a transaction it happens after the commit, and not at all after a rollback.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub fn notify(notice: Notice) {
    let kind = notice.kind.clone();
    if let Err(error) = notice.dispatch_background() {
        tracing::error!(%error, kind, "administrators not told");
    }
}

/// Writes `notice` for each active administrator who may open its record, the action fences of plugins included. Returns
/// how many were told.
///
/// # Errors
///
/// The kind is not declared; the grants or the database cannot be read.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn deliver(notice: &Notice) -> laravel::Result<u64> {
    let kinds = laravel::resolve::<NoticeKinds>().await?;
    let kind = kinds
        .get(&notice.kind)
        .ok_or_else(|| laravel::Error::msg(format!("unknown kind of notice `{}`", notice.kind)))?;
    if !(kind.found)(notice.id.clone()).await? {
        return Ok(0);
    }
    let active = AdminUser::query()
        .filter(AdminUser::status.eq(ACTIVE_STATUS))
        .get()
        .await?;
    let mut told = Vec::new();
    for admin in active {
        if notice.author.as_ref() != Some(&admin.id) && may_open(&admin, &kind, &notice.id).await? {
            told.push(admin.id);
        }
    }
    if told.is_empty() {
        return Ok(0);
    }
    let (content, id) = (notice.text.to_string(), record_id(&notice.id));
    let author = record_id(notice.author.as_deref().unwrap_or("0"));
    // WHY a transaction: on its own, the insert is sent again when the connection is lost, and everybody would be told twice.
    db::transaction(async |_| {
        db::query!(
            "INSERT INTO gp247_admin_notice (type, type_id, status, admin_id, admin_created, content, created_at, updated_at)
             SELECT {kind.key}, {id}, {UNREAD}, u.id, {author}, {content}, clock_timestamp() AT TIME ZONE 'UTC',
                    clock_timestamp() AT TIME ZONE 'UTC'
             FROM gp247_admin_user u WHERE u.id IN ({...told})"
        )
        .update()
        .await
    })
    .await
}

/// Whether `admin` may open the record `id` of `kind`, decided as for a request.
async fn may_open(admin: &AdminUser, kind: &NoticeKind, id: &str) -> laravel::Result<bool> {
    let Ok(path) = AdminPath::parse(&kind.path_of(id)) else {
        return Ok(false);
    };
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    let template = format!("{prefix}/{}", kind.path);
    let access = AdminAccess::for_user(Some(admin)).await?;
    let decision = access.check(Some(admin), "GET", Some(&path), Some(&template)).await?;
    Ok(decision.is_allowed())
}

/// A row as the bell and the screen show it.
#[derive(Debug, Clone, PartialEq, Eq, db::FromRow)]
pub struct NoticeRow {
    /// Row id.
    pub id: i64,
    /// Kind of record.
    pub r#type: String,
    /// Stored text ([`NoticeText`]).
    pub content: String,
    /// [`READ`] or [`UNREAD`].
    pub status: i32,
    /// When (ISO 8601, UTC).
    pub created_at: String,
}

/// An administrator reading their notices: whoever lost a screen since no longer reads what was told about it.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[derive(Debug, Clone)]
pub struct Reader {
    admin: String,
    /// Kinds whose screen is closed to the administrator.
    closed: Vec<&'static str>,
}

impl Reader {
    /// `admin` with what they may open now.
    ///
    /// # Errors
    ///
    /// The kinds or the grants cannot be read.
    pub async fn of(admin: &AdminUser) -> laravel::Result<Self> {
        let access = AdminAccess::for_user(Some(admin)).await?;
        let mut closed = Vec::new();
        for kind in laravel::resolve::<NoticeKinds>().await?.list() {
            // WHY no fence for a record: it decides about the one record, and there is a different one in every row.
            let opens = if kind.path.contains(ID) {
                AdminPath::parse(&kind.path_of("0")).is_ok_and(|path| access.may_view(&path))
            } else {
                may_open(admin, &kind, "").await?
            };
            if !opens {
                closed.push(kind.key);
            }
        }
        Ok(Self {
            admin: admin.id.clone(),
            closed,
        })
    }

    /// Whether notices of the kind `key` are shown.
    pub fn reads(&self, key: &str) -> bool {
        !self.closed.contains(&key)
    }

    /// The rows shown.
    fn rows(&self) -> db::Builder {
        let rows = own(&self.admin);
        if self.closed.is_empty() {
            rows
        } else {
            rows.filter(!col("type").is_in(&self.closed))
        }
    }
}

/// Rows of `admin`; every reading and writing of the screen starts here.
fn own(admin: &str) -> db::Builder {
    db::table(TABLE).filter(col("admin_id").eq(admin))
}

/// `query` with the columns of a [`NoticeRow`], newest first.
fn newest(query: db::Builder) -> db::Builder {
    query
        .select(["id", "type", "content", "status"])
        .add_select([
            db::raw!(r#"COALESCE(to_char(created_at, 'YYYY-MM-DD"T"HH24:MI:SS"Z"'), '')"#).alias("created_at"),
        ])
        .order_by(col("id").desc())
}

/// Unread notices of `reader`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn unread(reader: &Reader) -> laravel::Result<u64> {
    reader.rows().filter(col("status").eq(UNREAD)).count().await
}

/// The newest notices of `reader`, for the bell.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn latest(reader: &Reader) -> laravel::Result<Vec<NoticeRow>> {
    newest(reader.rows()).limit(LATEST).get::<NoticeRow>().await
}

/// What the screen shows; `None` leaves a filter out.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[derive(Debug, Clone, Default)]
pub struct Filters {
    /// Searched in what a notice says, in its kind and in the id of its record.
    pub keyword: Option<String>,
    /// Key of a kind.
    pub kind: Option<String>,
    /// Read ones, or unread ones.
    pub read: Option<bool>,
}

/// One page of the notices of `reader` matching `filters`, newest first. The keyword is searched in the text as `labels`
/// translate it.
///
/// # Errors
///
/// The kinds or the database cannot be read.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn list(
    reader: &Reader,
    filters: &Filters,
    labels: &Translator,
    page: u64,
) -> laravel::Result<Paginator<NoticeRow>> {
    let mut query = reader.rows();
    if let Some(kind) = &filters.kind {
        query = query.filter(col("type").eq(kind));
    }
    if let Some(read) = filters.read {
        query = query.filter(col("status").eq(if read { READ } else { UNREAD }));
    }
    if let Some(keyword) = &filters.keyword {
        query = query.filter(matching(reader, keyword, labels).await?);
    }
    newest(query).paginate::<NoticeRow>(PER_PAGE).page(page).await
}

/// Condition finding every word of `keyword` in the translated text, the values, the name of the kind or the id of the
/// record: what the administrator reads on one line is spread over these.
async fn matching(reader: &Reader, keyword: &str, labels: &Translator) -> laravel::Result<db::Condition> {
    let keys: Vec<String> = reader
        .rows()
        .select([db::raw!("split_part(content, '::', 1)").alias("text")])
        .distinct()
        .pluck::<String>("text")
        .await?;
    let texts: Vec<(String, String)> = keys
        .into_iter()
        .map(|key| (searchable(&labels.get(&key, &[])), key))
        .collect();
    let kinds: Vec<(String, &str)> = laravel::resolve::<NoticeKinds>()
        .await?
        .list()
        .iter()
        .map(|kind| (searchable(&labels.get(kind.label, &[])), kind.key))
        .collect();
    let words = keyword.split_whitespace().take(MAX_WORDS);
    Ok(db::all(words.map(|word| matching_word(word, &texts, &kinds))))
}

/// Condition finding `word`, given the searchable texts and kinds with their keys.
fn matching_word(word: &str, texts: &[(String, String)], kinds: &[(String, &str)]) -> db::Condition {
    let sought = word.to_lowercase();
    // WHY replace: only the values are searched, not the names of the placeholders.
    let mut found = col("type_id").contains(word)
        | db::raw!(
            "strpos(lower(regexp_replace(substr(content, strpos(content || '::', '::')), '::[A-Za-z0-9_]+?__', ' ', 'g')), {sought}) > 0"
        );
    let texts: Vec<&str> = texts
        .iter()
        .filter(|(text, _)| text.contains(&sought))
        .map(|(_, key)| key.as_str())
        .collect();
    if !texts.is_empty() {
        found |= db::raw!("split_part(content, '::', 1) in ({...texts})");
    }
    let kinds: Vec<&str> = kinds
        .iter()
        .filter(|(name, _)| name.contains(&sought))
        .map(|(_, key)| *key)
        .collect();
    if !kinds.is_empty() {
        found |= col("type").is_in(kinds);
    }
    found
}

/// Which notices to mark.
#[derive(Debug, Clone)]
pub enum Which {
    /// All of them.
    All,
    /// Those with these ids.
    Ids(Vec<i64>),
}

/// Marks notices of `admin` as read. Returns how many were unread.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn mark_read(admin: &str, which: &Which) -> laravel::Result<u64> {
    let unread = own(admin).filter(col("status").eq(UNREAD));
    let chosen = match which {
        Which::All => unread,
        Which::Ids(ids) => unread.filter(col("id").is_in(ids)),
    };
    chosen
        .update(values! { status: READ, updated_at: laravel::now() })
        .await
}

/// Deletes the notices `ids` of `admin`. Returns how many there were.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn delete(admin: &str, ids: &[i64]) -> laravel::Result<u64> {
    own(admin).filter(col("id").is_in(ids)).delete().await
}

/// Marks everything `admin` was told about the record of notice `id` as read, and says where the record is: `None` when
/// it is gone or the administrator may no longer open it.
///
/// # Errors
///
/// `404` when the notice is not the administrator's; the grants or the database cannot be read.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn open(admin: &AdminUser, id: i64) -> laravel::Result<Option<String>> {
    let (kind, record) = own(&admin.id)
        .filter(col("id").eq(id))
        .select(["type", "type_id"])
        .first::<(String, Option<String>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let record = record.unwrap_or_default();
    own(&admin.id)
        .filter(col("status").eq(UNREAD))
        .filter(col("id").eq(id) | (col("type").eq(&kind) & col("type_id").eq(&record)))
        .update(values! { status: READ, updated_at: laravel::now() })
        .await?;
    let Some(kind) = laravel::resolve::<NoticeKinds>().await?.get(&kind) else {
        return Ok(None);
    };
    let opens = may_open(admin, &kind, &record).await? && (kind.found)(record.clone()).await?;
    Ok(opens.then(|| kind.path_of(&record)))
}

/// Removes the notices read more than `read_days` days ago and those older than `days`, in batches. Returns how many.
///
/// # Errors
///
/// Database failures; the batches already removed stay removed.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn prune(read_days: u32, days: u32) -> laravel::Result<u64> {
    let whole = |days: u32| i32::try_from(days.max(MIN_KEEP_DAYS)).unwrap_or(i32::MAX);
    let (read_days, days) = (whole(read_days), whole(days));
    let now = laravel::now().timestamp().as_second();
    let mut removed = 0;
    loop {
        let batch: u64 = db::query!(
            "DELETE FROM gp247_admin_notice WHERE id IN (
                SELECT id FROM gp247_admin_notice
                WHERE created_at < (to_timestamp({now}) AT TIME ZONE 'UTC') - make_interval(days => {days})
                   OR (status = {READ}
                       AND COALESCE(updated_at, created_at)
                           < (to_timestamp({now}) AT TIME ZONE 'UTC') - make_interval(days => {read_days}))
                ORDER BY id LIMIT {PRUNE_BATCH}
             )"
        )
        .delete()
        .await?;
        removed += batch;
        if batch < PRUNE_BATCH.unsigned_abs() {
            return Ok(removed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_kind_replaces_its_namesake() {
        let mut config = Config::default();
        notice_kind(&mut config, NoticeKind::screen("Order", "old", "order"));
        notice_kind(&mut config, NoticeKind::screen("Admin", "a", "user"));
        notice_kind(&mut config, NoticeKind::screen("Order", "new", "order/detail/{id}"));
        let kinds = config.get::<NoticeKinds>().cloned().unwrap_or_default();
        let shown: Vec<_> = kinds.list().iter().map(|kind| (kind.key, kind.label)).collect();
        assert_eq!(shown, [("Admin", "a"), ("Order", "new")]);
        assert_eq!(
            kinds.get("Order").map(|kind| kind.path_of("OD-1")).as_deref(),
            Some("order/detail/OD-1")
        );
        assert!(kinds.get("Cart").is_none());
    }
}
