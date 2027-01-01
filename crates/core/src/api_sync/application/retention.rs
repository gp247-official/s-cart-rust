//! Keeps the event log to the days the server allows, and remembers up to where it was cleaned, so a reader who fell behind is
//! told to start over instead of missing events without knowing.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-retention

use laravel::db;
use laravel::time::ToSpan;
use laravel::time::civil::DateTime;

use super::clock::stamp;
use super::config::EventLogConfig;
use crate::kernel::StoreId;
use crate::system_cli::domain::health::{HealthLevel, HealthReport};
use crate::system_cli::{CheckFuture, HealthCheck};

/// Setting holding the last event cleaned.
const MARK: &str = "api_event_pruned_upto";
/// Rows removed by one statement, so no lock is held for long.
const BATCH: i64 = 1000;
/// Days past the limit after which the cleaning is taken to have stopped.
const LATE_DAYS: i64 = 2;

/// The oldest moment still kept, `extra` days further back.
fn oldest_kept(extra: i64) -> DateTime {
    let days = laravel::config().section::<EventLogConfig>().keep_days() + extra;
    stamp().saturating_sub(days.days())
}

/// The last event cleaned; `0` when none was.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-retention
pub async fn pruned_upto() -> laravel::Result<i64> {
    let store = StoreId::global();
    let store = store.as_str();
    let mark = db::query!("SELECT value FROM gp247_admin_config WHERE key = {MARK} AND store_id = {store}")
        .scalar::<Option<String>>()
        .await?;
    Ok(mark.flatten().and_then(|mark| mark.trim().parse().ok()).unwrap_or(0))
}

/// Removes the events and the deliveries older than the server keeps; returns how many events. A delivery still waiting that
/// long belongs to a webhook that is off or gone, and its event is no longer there to send.
///
/// # Errors
///
/// Database failures; what was removed so far stays removed.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-retention
pub async fn prune() -> laravel::Result<usize> {
    let limit = oldest_kept(0);
    let mut removed = 0;
    loop {
        let batch = prune_events(limit).await?;
        removed += batch;
        if batch < usize::try_from(BATCH).unwrap_or(usize::MAX) {
            break;
        }
    }
    while db::query!(
        "DELETE FROM gp247_api_webhook_delivery WHERE id IN
             (SELECT id FROM gp247_api_webhook_delivery WHERE updated_at < {limit} ORDER BY id LIMIT {BATCH})"
    )
    .delete()
    .await?
        >= u64::try_from(BATCH).unwrap_or(u64::MAX)
    {}
    Ok(removed)
}

/// Removes one batch of events, and moves the mark with them: a reader never finds events gone that the mark does not own up
/// to.
async fn prune_events(limit: DateTime) -> laravel::Result<usize> {
    let store = StoreId::global();
    let store = store.as_str();
    db::transaction(async |_| {
        let ids = db::query!(
            "DELETE FROM gp247_api_event WHERE id IN
                 (SELECT id FROM gp247_api_event WHERE occurred_at < {limit} ORDER BY id LIMIT {BATCH}) RETURNING id"
        )
        .delete_returning_all_as::<(i64,)>()
        .await?;
        if let Some(last) = ids.iter().map(|(id,)| id).max() {
            let mark = last.to_string();
            db::query!(
                r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort, detail)
                   VALUES ('global', 'api_config', {MARK}, {mark}, 0, {store}, 99, '')
                   ON CONFLICT (key, store_id) DO UPDATE
                   SET value = GREATEST(NULLIF(gp247_admin_config.value, '')::bigint, EXCLUDED.value::bigint)::text"#
            )
            .insert()
            .await?;
        }
        Ok(ids.len())
    })
    .await
}

/// `api_events`: whether the log is cleaned as it should be.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-retention
pub struct EventLogCheck;

impl HealthCheck for EventLogCheck {
    fn name(&self) -> &'static str {
        "api_events"
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let limit = oldest_kept(LATE_DAYS);
            let late = db::query!("SELECT EXISTS (SELECT 1 FROM gp247_api_event WHERE occurred_at < {limit})")
                .scalar::<bool>()
                .await?;
            Ok(if late.unwrap_or(false) {
                HealthReport::new(
                    HealthLevel::Warning,
                    "old sync events are not removed: check that the scheduler runs",
                )
            } else {
                HealthReport::new(HealthLevel::Ok, "old sync events are removed on time")
            })
        })
    }
}
