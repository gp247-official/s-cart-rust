//! Failed sign-ins (`gp247_admin_login_failure`, S-Cart PHP `LoginFailureRecorder` and `LoginFailureSettings`): what the
//! sign-in forms record, the setting choosing the recorded groups, the list of the screen and the removal of old rows.
//! Recording never changes the answer of a sign-in.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-login-failure-log
// @aidlc-story US-admin-shell-login-failure-list
// @aidlc-adr ADR-admin-shell-operation-log-middleware

use std::collections::BTreeSet;

use laravel::cache;
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::time::ZonedDateTime;
use laravel::time::civil::Date;
use serde::Serialize;

use super::authentication::Throttled;
use super::registry::AdminRegistry;
use crate::admin_shell::domain::login_failure::{
    AUDIENCES_KEY, Attempt, FailureReason, FailureRow, MAX_ROWS_PER_MINUTE, MIN_KEEP_DAYS, recorded_audiences,
};
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::StoreId;

/// Table of the rows.
const TABLE: &str = "gp247_admin_login_failure";
/// Cache flag telling that a row could not be written in the last 24 hours; the system alerts read it.
pub const WRITE_ERROR_FLAG: &str = "gp247:login-failure:write-error";
/// Table and code of the setting.
const CONFIG_TABLE: &str = "gp247_admin_config";
const CONFIG_CODE: &str = "admin_security";
/// Rows of one page.
pub const PER_PAGE: u64 = 30;
/// Rows removed per statement.
const PRUNE_BATCH: i64 = 5_000;

/// Records a sign-in refused for a wrong name or password.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-log
pub async fn record_failed(attempt: &Attempt<'_>) {
    keep_answer(async { write(attempt, FailureReason::InvalidCredentials).await.map(drop) }).await;
}

/// Records a sign-in refused for too many attempts, once per limit and the time it counts over: a client that keeps
/// trying must not fill the table.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-log
pub async fn record_throttled(attempt: &Attempt<'_>, refused: &Throttled) {
    keep_answer(async {
        let once = format!("gp247:login-failure:throttled:{}", refused.key);
        // WHY not the waiting time: it ends as soon as a single attempt is allowed again.
        if !cache::add(&once, true, refused.window).await? {
            return Ok(());
        }
        let written = write(attempt, FailureReason::Throttled).await;
        if !matches!(written, Ok(true)) {
            // WHY: nothing was recorded, so the next blocked attempt must try again.
            cache::forget(&once).await?;
        }
        written.map(drop)
    })
    .await;
}

/// Runs a recording; its failure raises the flag of the alerts and is logged without what was typed.
async fn keep_answer(recording: impl Future<Output = laravel::Result<()>>) {
    let Err(error) = recording.await else { return };
    tracing::error!(%error, "failed sign-in not recorded");
    if let Err(error) = cache::put(WRITE_ERROR_FLAG, true, 24.hours()).await {
        tracing::warn!(%error, "the alert about unrecorded sign-ins could not be raised");
    }
}

/// Writes the row when the group is recorded and its rows of this minute are not used up. Returns whether it did.
async fn write(attempt: &Attempt<'_>, reason: FailureReason) -> laravel::Result<bool> {
    let audience = attempt.audience;
    if !audiences().await?.contains(audience) {
        return Ok(false);
    }
    let minute = Limit::per_minute(MAX_ROWS_PER_MINUTE);
    if rate_limit::attempt(&format!("gp247:login-failure:rows:{audience}"), minute)
        .await?
        .is_err()
    {
        if cache::add(&format!("gp247:login-failure:full:{audience}"), true, 1.minutes()).await? {
            tracing::warn!(
                audience,
                "too many failed sign-ins to record; some are missing from the list"
            );
        }
        return Ok(false);
    }
    let row = FailureRow::from(attempt);
    // WHY a transaction: inside one of the caller's, it is a savepoint, so a failed row does not undo the caller's work.
    db::transaction(async |_| {
        db::table(TABLE)
            .insert(values! {
                audience: audience,
                channel: "web",
                identity: row.identity.as_deref(),
                account_id: row.account_id.as_deref(),
                reason: reason.code(),
                ip: row.ip.as_deref(),
                user_agent: row.user_agent.as_deref(),
                created_at: laravel::now(),
            })
            .await
    })
    .await?;
    Ok(true)
}

/// What the list shows; `None` leaves a filter out.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-list
#[derive(Debug, Clone, Default)]
pub struct Filters {
    /// Group of accounts.
    pub audience: Option<String>,
    /// Part of the address.
    pub ip: Option<String>,
    /// Part of the name typed.
    pub identity: Option<String>,
    /// First day.
    pub from: Option<Date>,
    /// Last day.
    pub to: Option<Date>,
}

/// A row as the screen shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct ListedFailure {
    /// Row id.
    pub id: i64,
    /// When (`YYYY-MM-DD HH:MM:SS`).
    pub created_at: String,
    /// Group of accounts.
    pub audience: String,
    /// `web`, or `api` for a token client.
    pub channel: String,
    /// Name typed.
    pub identity: Option<String>,
    /// Whether an account has that name.
    pub known: bool,
    /// Why it failed.
    pub reason: String,
    /// Address of the client.
    pub ip: Option<String>,
    /// Browser of the client.
    pub user_agent: Option<String>,
}

/// One page of the failed sign-ins matching `filters`, newest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-list
pub async fn list(filters: &Filters, page: u64) -> laravel::Result<Paginator<ListedFailure>> {
    db::table(TABLE)
        .select(["id", "audience", "channel", "identity", "reason", "ip", "user_agent"])
        .add_select([
            db::raw!("COALESCE(to_char(created_at, 'YYYY-MM-DD HH24:MI:SS'), '')").alias("created_at"),
            db::raw!("account_id IS NOT NULL").alias("known"),
        ])
        .when_some(filters.audience.clone(), |rows, audience| {
            rows.filter(col("audience").eq(audience))
        })
        .when_some(filters.ip.clone(), |rows, ip| rows.filter(col("ip").contains(&ip)))
        .when_some(filters.identity.clone(), |rows, identity| {
            rows.filter(col("identity").contains(&identity))
        })
        .when_some(filters.from.map(|day| day.to_string()), |rows, from| {
            rows.filter(db::raw!("created_at >= CAST({from} AS date)"))
        })
        .when_some(filters.to.map(|day| day.to_string()), |rows, to| {
            rows.filter(db::raw!("created_at < CAST({to} AS date) + 1"))
        })
        // WHY the table is named: `created_at` alone is the text above, for which no index exists.
        .order_by(col("gp247_admin_login_failure.created_at").desc())
        .order_by(col("id").desc())
        .paginate::<ListedFailure>(PER_PAGE)
        .page(page.max(1))
        .await
}

/// Saves which groups are recorded. A group the site does not have is refused and nothing is saved.
///
/// # Errors
///
/// The outer error is a database or cache failure; the inner one is the unknown group.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-list
pub async fn save_audiences(chosen: &[String]) -> laravel::Result<Result<(), String>> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let known = |key: &String| {
        registry
            .password_audiences()
            .iter()
            .any(|audience| audience.key == *key)
    };
    if let Some(unknown) = chosen.iter().find(|key| !known(key)) {
        return Ok(Err(unknown.clone()));
    }
    let chosen: BTreeSet<&str> = chosen.iter().map(String::as_str).collect();
    let value = chosen.into_iter().collect::<Vec<_>>().join(",");
    let (store, now) = (StoreId::global(), laravel::now());
    db::table(CONFIG_TABLE)
        .upsert(
            [values! {
                group: "global",
                code: CONFIG_CODE,
                key: AUDIENCES_KEY,
                value: value.as_str(),
                detail: "admin.login_failures.audiences",
                security: 0,
                store_id: store.as_str(),
                sort: 0,
                created_at: now.clone(),
                updated_at: now,
            }],
            ["key", "store_id"],
            ["value", "updated_at"],
        )
        .await?;
    laravel::resolve::<CoreConfigRepository>()
        .await?
        .invalidate(&store)
        .await?;
    Ok(Ok(()))
}

/// The groups recorded now.
///
/// # Errors
///
/// The registry or the configuration cannot be read.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-list
pub async fn audiences() -> laravel::Result<BTreeSet<String>> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let configuration = laravel::resolve::<CoreConfigRepository>().await?;
    let saved = configuration.get(&StoreId::global(), AUDIENCES_KEY).await?;
    let known = registry
        .password_audiences()
        .iter()
        .map(|audience| audience.key.as_str());
    Ok(recorded_audiences(saved.as_deref(), known))
}

/// Removes the rows older than `days` days, in batches. Returns how many.
///
/// # Errors
///
/// Database failures; the batches already removed stay removed.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-log
pub async fn prune(now: &ZonedDateTime, days: u32) -> laravel::Result<u64> {
    let days = i32::try_from(days.max(MIN_KEEP_DAYS)).unwrap_or(i32::MAX);
    let now = now.timestamp().as_second();
    let mut removed = 0;
    loop {
        let batch: u64 = db::query!(
            "DELETE FROM gp247_admin_login_failure WHERE id IN (
                SELECT id FROM gp247_admin_login_failure
                WHERE created_at < (to_timestamp({now}) AT TIME ZONE 'UTC') - make_interval(days => {days})
                ORDER BY created_at LIMIT {PRUNE_BATCH}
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
