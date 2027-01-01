//! What happened in the shop, from the event log.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-recent-changes-read

use gp247_core::api_sync::application::clock::{stamp, written};
use gp247_core::api_sync::application::config::EventLogConfig;
use gp247_core::api_sync::application::events::{self, EventQuery, EventRow, is_recording};
use gp247_core::compat_foundation::application::api::changes::moment;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::Told;
use crate::plugin_mcp_server::application::caller::Caller;
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};

/// Hours looked back when nobody says from when.
const USUAL_HOURS: i32 = 24;

/// What changed since a moment, of the kinds the account may read.
///
/// # Errors
///
/// A parameter that cannot be meant; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-recent-changes-read
pub async fn recent(caller: &Caller, sent: &Arguments) -> Told {
    if !is_recording().await {
        return Ok(json!({
            "enabled": false,
            "hint": "The event log is turned off on this site. An administrator can turn it on on the API management screen \
                     (Event log).",
        }));
    }
    let now = stamp();
    let oldest = now.saturating_sub(laravel::config().section::<EventLogConfig>().keep_days().days());
    let since = match sent.text("since", 40)? {
        None => now.saturating_sub(USUAL_HOURS.hours()),
        Some(text) => moment(&text).ok_or_else(|| {
            Refusal(format!(
                "Invalid since \"{text}\" (expected an ISO 8601 date-time, e.g. 2026-12-31T08:00:00+07:00)."
            ))
        })?,
    };
    let since = since.max(oldest);
    let wanted = sent.texts("types", 20)?;
    let readable = caller.events().await?.0;
    let query = EventQuery {
        after: sent.whole("after", 0, i64::MAX)?.unwrap_or(0),
        since: Some(since),
        kinds: readable
            .into_iter()
            .filter(|kind| wanted.is_empty() || wanted.iter().any(|name| name == kind))
            .collect(),
        store: caller.only_store().map(|store| store.to_string()),
        size: sent.whole("limit", 1, 100)?.unwrap_or(50).unsigned_abs(),
    };
    let page = events::read(&query).await?;
    Ok(json!({
        "enabled": true,
        "since": written(since),
        "events": page.events.iter().map(EventRow::payload).collect::<Vec<Value>>(),
        "next_after": page.next,
        "has_more": page.more,
    }))
}
