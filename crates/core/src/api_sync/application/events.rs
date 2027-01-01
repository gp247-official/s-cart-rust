//! The event log: what happened in the shop, in order, for outside systems to follow. The log is off until the owner turns it
//! on, and recording never fails the work it tells about.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-record
// @aidlc-story US-api-sync-event-read

use laravel::config::Config;
use laravel::db::{self, col};
use laravel::time::ToSpan;
use laravel::time::civil::DateTime;
use serde_json::{Value, json};

use super::clock::{stamp, written};
use super::config::EventLogConfig;
use super::delivery;
use crate::api_sync::domain::event_type::EventTypes;
use crate::compat_foundation::application::api::switches::{ApiState, ApiSwitch};
use crate::compat_foundation::application::change_origin::ChangeOrigin;

/// Switch of the log.
pub const EVENT_LOG: ApiSwitch = ApiSwitch {
    key: "api_event_log",
    label: "admin.api_connection.event_log",
    default: false,
};
/// Table of the log.
pub const TABLE: &str = "gp247_api_event";
/// Longest id of what an event is about.
const SUBJECT_MAX: usize = 100;

/// Something that happened.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-record
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvent {
    /// Name of its kind.
    pub kind: &'static str,
    /// Id of the order, product or customer it is about.
    pub subject: String,
    /// Store it happened in.
    pub store: Option<String>,
    /// What it says; fields its kind does not allow are dropped.
    pub data: Value,
}

/// Whether the owner turned the log on. When that cannot be read nothing is recorded.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-record
pub async fn is_recording() -> bool {
    match ApiState::read().await {
        Ok(state) => state.is_on(EVENT_LOG.key),
        Err(error) => {
            tracing::error!(%error, "events not recorded: the switch of the event log cannot be read");
            false
        }
    }
}

/// Kinds of events of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-record
pub fn event_types(config: &mut Config) -> &mut EventTypes {
    if config.get::<EventTypes>().is_none() {
        config.set(EventTypes::default());
    }
    config
        .get_mut::<EventTypes>()
        .expect("the kinds were inserted just above")
}

/// The kinds of the application.
pub fn known_types() -> EventTypes {
    laravel::config().get::<EventTypes>().cloned().unwrap_or_default()
}

/// Writes `happened` to the log and hands each event to the webhooks that want it. Call it once the change itself is saved
/// (from a listener), after [`is_recording`]. A failure is reported and nothing else: the change has already happened.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-record
pub async fn record(happened: Vec<NewEvent>) {
    match write(happened).await {
        Ok(owed) => delivery::send_soon(owed).await,
        Err(error) => laravel::report(error.context("events not recorded")),
    }
}

/// Writes the events and what the webhooks are owed; returns the deliveries.
async fn write(happened: Vec<NewEvent>) -> laravel::Result<Vec<i64>> {
    let kinds = known_types();
    let origin = ChangeOrigin::current();
    let (actor_kind, actor_id) = origin
        .actor
        .map_or((None, None), |actor| (Some(actor.kind), Some(actor.id)));
    let source = origin.source.as_str();
    let now = stamp();
    db::transaction(async |_| {
        let mut owed = Vec::new();
        for event in &happened {
            let Some(kind) = kinds.get(event.kind) else {
                tracing::warn!(event = event.kind, "event of an unknown kind dropped");
                continue;
            };
            let (name, store) = (kind.name, event.store.as_deref());
            let subject: String = event.subject.chars().take(SUBJECT_MAX).collect();
            let data = kind.keep(event.data.clone()).to_string();
            let id = db::query!(
                "INSERT INTO gp247_api_event (type, subject_id, store_id, source, actor_type, actor_id, data, occurred_at)
                 VALUES ({name}, {subject}, {store}, {source}, {actor_kind}, {actor_id}, {data}, {now}) RETURNING id"
            )
            .insert_returning_as::<(i64,)>()
            .await?;
            if let Some((id,)) = id {
                owed.extend(delivery::owe(id, name).await?);
            }
        }
        Ok(owed)
    })
    .await
}

/// An event as stored.
#[derive(Debug, Clone, db::FromRow)]
pub struct EventRow {
    /// Place in the log.
    pub id: i64,
    /// Name of its kind.
    pub r#type: String,
    subject_id: String,
    store_id: Option<String>,
    source: String,
    actor_type: Option<String>,
    actor_id: Option<String>,
    data: Option<String>,
    occurred_at: Option<DateTime>,
}

impl EventRow {
    /// The event as an application reads it, here and in a webhook.
    pub fn payload(&self) -> Value {
        let actor = self
            .actor_type
            .as_ref()
            .map(|kind| json!({ "type": kind, "id": self.actor_id }));
        let data: Option<Value> = self.data.as_deref().and_then(|data| serde_json::from_str(data).ok());
        json!({
            "id": self.id,
            "type": self.r#type,
            "subject_id": self.subject_id,
            "store_id": self.store_id,
            "source": self.source,
            "actor": actor,
            "data": data.filter(Value::is_object).unwrap_or_else(|| json!({})),
            "occurred_at": self.occurred_at.map(written),
        })
    }
}

/// Columns of [`EventRow`].
const COLUMNS: [&str; 9] = [
    "id",
    "type",
    "subject_id",
    "store_id",
    "source",
    "actor_type",
    "actor_id",
    "data",
    "occurred_at",
];

/// The part of the log a reader asks for.
#[derive(Debug, Clone)]
pub struct EventQuery {
    /// Last event handled.
    pub after: i64,
    /// First moment wanted, in UTC.
    pub since: Option<DateTime>,
    /// Kinds wanted, of those the reader may see.
    pub kinds: Vec<&'static str>,
    /// Store to keep to; `None` for all.
    pub store: Option<String>,
    /// Most events of the answer.
    pub size: u64,
}

/// A page of the log.
#[derive(Debug)]
pub struct EventPage {
    /// The events, oldest first.
    pub events: Vec<EventRow>,
    /// Whether more follow.
    pub more: bool,
    /// Where to read on. On the last page that is the end of the log and not the last event shown: a reader whose kinds are
    /// rare would otherwise stand still while the log is cleaned past it, and be told it missed what it may not even see.
    pub next: i64,
}

/// Events after `query.after`, oldest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-read
pub async fn read(query: &EventQuery) -> laravel::Result<EventPage> {
    let end = settled_end().await?;
    let mut rows = db::table(TABLE)
        .select(COLUMNS)
        .filter(col("id").gt(query.after))
        .filter(col("id").le(end))
        .filter(col("type").is_in(query.kinds.clone()));
    if let Some(since) = query.since {
        rows = rows.filter(col("occurred_at").ge(since));
    }
    if let Some(store) = &query.store {
        rows = rows.filter(col("store_id").eq(store.as_str()));
    }
    let mut events = rows
        .order_by(col("id").asc())
        .limit(query.size + 1)
        .get::<EventRow>()
        .await?;
    let size = usize::try_from(query.size).unwrap_or(usize::MAX);
    let more = events.len() > size;
    events.truncate(size);
    let next = match events.last() {
        Some(last) if more => last.id,
        _ => query.after.max(end),
    };
    Ok(EventPage { events, more, next })
}

/// The last event before the first one that has not settled. WHY not simply the settled ones: ids are given out in another order
/// than the times, and a reader who moved past an event still held back would never see it.
async fn settled_end() -> laravel::Result<i64> {
    let cutoff = stamp().saturating_sub(laravel::config().section::<EventLogConfig>().settle().seconds());
    let end = db::query!(
        "SELECT COALESCE((SELECT MIN(id) - 1 FROM gp247_api_event WHERE occurred_at > {cutoff}),
                         (SELECT MAX(id) FROM gp247_api_event), 0)"
    )
    .scalar::<i64>()
    .await?;
    Ok(end.unwrap_or(0))
}

/// The event `id`, while it is kept.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: i64) -> laravel::Result<Option<EventRow>> {
    db::table(TABLE).select(COLUMNS).filter(col("id").eq(id)).first().await
}
