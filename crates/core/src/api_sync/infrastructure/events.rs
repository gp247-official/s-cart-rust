//! `GET /api/v2/core/events`: the event log, a page at a time.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-read

use laravel::axum::extract::Query as UriQuery;
use laravel::http::Request;
use laravel::prelude::Json;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use super::event_gate::ReadableEvents;
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::api_sync::application::events::{self, EVENT_LOG, EventQuery, EventRow};
use crate::api_sync::application::retention::pruned_upto;
use crate::compat_foundation::application::api::failure::ApiFailure;
use crate::compat_foundation::application::api::switches::ApiState;

/// Events of a page when the reader does not say.
const PAGE_SIZE: u64 = 100;
/// Most events of a page.
const PAGE_MAX: u64 = 500;
/// The owner has the log off.
const LOG_OFF: ApiFailure = ApiFailure::new(
    409,
    "event_log_disabled",
    "The event log is turned off on the API management screen",
);
/// Events the reader has not seen were cleaned.
const CURSOR_EXPIRED: ApiFailure = ApiFailure::new(
    410,
    "cursor_expired",
    "Events after this cursor were cleaned; resync with updated_since and read events from the start",
);

/// What a reader sent.
#[derive(Debug, Default, PartialEq, Eq)]
struct Asked {
    after: Option<i64>,
    /// Kinds named by `filter[type]`; `None` for all.
    kinds: Option<Vec<String>>,
    size: u64,
}

/// Reads the parameters; the last of a name sent twice counts, and one this list does not know changes nothing.
fn asked(pairs: &[(String, String)]) -> Result<Asked, InvalidInput> {
    let mut wrong = InvalidInput::new();
    let last = |name: &str| {
        pairs
            .iter()
            .rfind(|(sent, _)| sent == name)
            .map(|(_, value)| value.trim())
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let after = last("after").map(|text| text.parse::<i64>().ok().filter(|_| digits(text)));
    if after == Some(None) || pairs.iter().any(|(name, _)| name.starts_with("after[")) {
        wrong.add("after", "after must be the id of the last event you handled.");
    }
    let size = last("page[size]").map(|text| text.parse::<u64>().ok().filter(|_| digits(text)));
    if size == Some(None) {
        wrong.add("page", "page[size] must be a whole number.");
    }
    let malformed = |name: &str| name == "filter" || name.starts_with("filter[type][");
    if pairs.iter().any(|(name, _)| malformed(name)) {
        wrong.add("filter", "filter[type] is a comma-separated list of event types.");
    }
    if !wrong.is_empty() {
        return Err(wrong);
    }
    Ok(Asked {
        after: after.flatten(),
        kinds: last("filter[type]").map(|kinds| kinds.split(',').map(|kind| kind.trim().to_owned()).collect()),
        size: size.flatten().unwrap_or(PAGE_SIZE).clamp(1, PAGE_MAX),
    })
}

/// A page of the events after `after`, oldest first, of the kinds the administrator may read.
///
/// # Errors
///
/// `409 event_log_disabled`; `410 cursor_expired` when events the reader has not seen were cleaned; `422`; database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-read
pub async fn index(request: Request) -> laravel::Result<Json<Value>> {
    if !ApiState::read().await?.is_on(EVENT_LOG.key) {
        return Err(LOG_OFF.into_error());
    }
    let UriQuery(pairs) = UriQuery::<Vec<(String, String)>>::try_from_uri(request.uri())
        .map_err(|_| ApiFailure::new(400, "http_error", "The address cannot be read").into_error())?;
    let asked = asked(&pairs)?;
    let unbound = || laravel::Error::msg("the route of the event log has no reader bound");
    let ReadableEvents(readable) = request.extension::<ReadableEvents>().ok_or_else(unbound)?;
    let store = request.extension::<AdminStore>().ok_or_else(unbound)?;
    let query = EventQuery {
        after: asked.after.unwrap_or(0),
        since: None,
        kinds: readable
            .iter()
            .copied()
            .filter(|kind| {
                asked
                    .kinds
                    .as_ref()
                    .is_none_or(|asked| asked.iter().any(|one| one == kind))
            })
            .collect(),
        store: store.record_filter().map(ToString::to_string),
        size: asked.size,
    };
    let page = events::read(&query).await?;
    // WHY after the read: events cleaned while the page was read are then owned up to.
    let cleaned = pruned_upto().await?;
    // WHY only with a cursor: a first read starts from the oldest event still kept.
    if asked.after.is_some_and(|after| after < cleaned) {
        return Err(CURSOR_EXPIRED.into_error());
    }
    Ok(Json(json!({
        "data": page.events.iter().map(EventRow::payload).collect::<Vec<_>>(),
        "meta": { "per_page": query.size, "next_after": page.next.max(cleaned), "has_more": page.more },
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(pairs: &[(&str, &str)]) -> Result<Asked, InvalidInput> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        asked(&pairs)
    }

    #[test]
    fn a_reader_names_the_last_event_and_the_kinds() {
        assert_eq!(ask(&[]).unwrap().size, PAGE_SIZE);
        let sent = ask(&[("after", "12"), ("filter[type]", "a.b, c.d"), ("page[size]", "9999")]).unwrap();
        assert_eq!((sent.after, sent.size), (Some(12), PAGE_MAX));
        assert_eq!(sent.kinds.unwrap(), ["a.b", "c.d"]);
        assert_eq!(ask(&[("page[size]", "0")]).unwrap().size, 1);
    }

    #[test]
    fn what_cannot_be_read_is_refused() {
        for sent in [
            ("after", "x"),
            ("after", ""),
            ("after", "+1"),
            ("after", "-1"),
            ("after", "99999999999999999999"),
            ("after[]", "1"),
            ("filter", "a.b"),
            ("filter[type][]", "a.b"),
            ("page[size]", "many"),
        ] {
            assert!(ask(&[sent]).is_err(), "{sent:?}");
        }
    }
}
