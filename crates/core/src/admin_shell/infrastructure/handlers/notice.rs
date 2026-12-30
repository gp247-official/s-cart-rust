//! The notices of the signed-in administrator (S-Cart PHP `NoticeList` and the bell of its header): the screen
//! (`core::notice/Index`), what the bell shows, and the stream telling an open page that something new came. Everybody
//! signed in may use them; nothing here reads or changes the notices of somebody else.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

use std::time::Instant;

use laravel::auth::Authenticated;
use laravel::axum::http::HeaderMap;
use laravel::container::Inject;
use laravel::http::sse::{Event, EventStream};
use laravel::http::{HeaderValue, Next, header, middleware};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use serde::Serialize;

use super::auth::STATUS_FLASH;
use crate::admin_shell::application::notice_hub::NoticeHub;
use crate::admin_shell::application::notices::{self, Filters, NoticeKinds, NoticeRow, Reader, Which};
use crate::admin_shell::application::translator::{Translator, trans, translator};
use crate::admin_shell::domain::list_query::search_keyword;
use crate::admin_shell::domain::notice::{NoticeText, READ};
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::admin_shell::infrastructure::notice_retention::kept_days;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;

/// Admin path of the screen.
pub const NOTICE_PATH: &str = "notice";

/// Filters and page, from the query string; a value that cannot be read leaves its filter out.
#[laravel::query]
pub struct NoticeQuery {
    q: Option<String>,
    kind: Option<String>,
    /// `read` or `unread`.
    state: Option<String>,
    page: Option<u64>,
}

/// Notices to mark as read: the chosen ones, or all of them.
#[laravel::input]
#[validate(authenticated)]
pub struct Marking {
    #[serde(default)]
    #[validate(max_items(100))]
    ids: Vec<i64>,
    #[serde(default)]
    all: bool,
}

/// Notices to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct NoticeDeletion {
    #[validate(required, max_items(100))]
    ids: Vec<i64>,
}

/// A notice as a page receives it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NoticeView {
    id: i64,
    /// Name of the kind; its key when no installed crate declares it.
    kind: String,
    text: String,
    read: bool,
    created_at: String,
}

impl NoticeView {
    /// `row` in the language of `labels`.
    fn new(row: NoticeRow, kinds: &NoticeKinds, labels: &Translator) -> Self {
        let text = NoticeText::parse(&row.content);
        let translated = labels.get(text.key(), &text.values());
        Self {
            id: row.id,
            kind: kinds
                .get(&row.r#type)
                .map_or(row.r#type, |kind| labels.get(kind.label, &[])),
            text: text.shown(translated),
            read: row.status == READ,
            created_at: row.created_at,
        }
    }
}

/// The screen, newest notices first.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn index(
    Query(params): Query<NoticeQuery>,
    Authenticated(user): Authenticated<AdminUser>,
    kinds: Inject<NoticeKinds>,
) -> laravel::Result<Page> {
    let filters = Filters {
        keyword: params.q.as_deref().and_then(search_keyword),
        kind: params.kind.filter(|kind| kinds.get(kind).is_some()),
        read: match params.state.as_deref() {
            Some("read") => Some(true),
            Some("unread") => Some(false),
            _ => None,
        },
    };
    let labels = translator().await?;
    let reader = Reader::of(&user).await?;
    let rows = notices::list(&reader, &filters, &labels, params.page.unwrap_or(1))
        .await?
        .map(|row| NoticeView::new(row, &kinds, &labels))
        .with_query_string();
    let choices: Vec<_> = kinds
        .list()
        .iter()
        .filter(|kind| reader.reads(kind.key))
        .map(|kind| serde_json::json!({ "key": kind.key, "label": labels.get(kind.label, &[]) }))
        .collect();
    let (read_days, days) = kept_days();
    Ok(inertia::render(
        "core::notice/Index",
        props! {
            "rows" => rows,
            "kinds" => choices,
            "filters" => serde_json::json!({
                "q": filters.keyword,
                "kind": filters.kind,
                "state": filters.read.map(|read| if read { "read" } else { "unread" }),
            }),
            "unread" => notices::unread(&reader).await?,
            "keepDays" => serde_json::json!({ "read": read_days, "all": days }),
        },
    ))
}

/// What the bell shows: the number of unread notices and the newest ones, and how long it may go on without anybody
/// touching the page. Its requests keep the session alive, so it rests long before an idle session would end.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn latest(
    Authenticated(user): Authenticated<AdminUser>,
    kinds: Inject<NoticeKinds>,
    session: Session,
) -> laravel::Result<Response> {
    // WHY: a message waiting for the next page must not be used up by a request nobody sees.
    session.reflash();
    let labels = translator().await?;
    let reader = Reader::of(&user).await?;
    let items: Vec<NoticeView> = notices::latest(&reader)
        .await?
        .into_iter()
        .map(|row| NoticeView::new(row, &kinds, &labels))
        .collect();
    let unread = notices::unread(&reader).await?;
    let rest_after = laravel::config().session.lifetime.as_secs() / 2;
    let bell = serde_json::json!({ "unread": unread, "items": items, "restAfter": rest_after });
    Ok(Json(bell)
        .with_header("cache-control", "no-store, private")
        .into_response())
}

/// Has the framework treat a request for an event stream as one of a script, which a browser does not say: an ended
/// session is then refused instead of sent to the sign-in page, and the stream is never kept as the page to go back to.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[middleware]
pub async fn streams_are_no_pages(mut request: Request, next: Next) -> Response {
    if request.header(header::ACCEPT) == Some("text/event-stream") {
        let headers = request.headers_mut();
        headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert("x-requested-with", HeaderValue::from_static("XMLHttpRequest"));
    }
    next.run(request).await
}

/// Tells an open page when something new came: `ready` once it listens, `changed` for every news, and `renew` when the
/// server ends the stream so that signing out, a locked account or a new language take effect.
///
/// # Errors
///
/// `429` when the administrator or the web server has enough streams; the page then asks now and then instead.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn stream(
    Authenticated(user): Authenticated<AdminUser>,
    hub: Inject<NoticeHub>,
    session: Session,
) -> laravel::Result<EventStream> {
    session.reflash();
    let Some(listening) = hub.listen(&user.id) else {
        return Err(laravel::abort(429));
    };
    let ends = Instant::now() + hub.limits().lifetime;
    let stream = EventStream::channel(async move |sender| {
        sender.send(Event::new("ready", "")).await?;
        loop {
            let left = ends.saturating_duration_since(Instant::now());
            if task::timeout(left, listening.changed()).await.is_err() {
                break;
            }
            sender.send(Event::new("changed", "")).await?;
        }
        sender.send(Event::new("renew", "")).await?;
        Ok(())
    });
    Ok(stream.without_end_event())
}

/// Marks notices as read. The bell, which reads its notices again by itself, gets no page back.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn read(
    headers: HeaderMap,
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<Marking>,
) -> laravel::Result<Response> {
    let which = if form.all { Which::All } else { Which::Ids(form.ids) };
    notices::mark_read(&user.id, &which).await?;
    if !headers.contains_key("x-inertia") {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Redirect::back().into_response())
}

/// Deletes notices.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn destroy(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<NoticeDeletion>,
) -> laravel::Result<Redirect> {
    let count = notices::delete(&user.id, &form.ids).await?.to_string();
    inertia::flash(STATUS_FLASH, trans("admin.notice.deleted", &[("count", &count)]).await?)?;
    Ok(Redirect::back())
}

/// Marks a notice as read and leads to its record, or to the list when the record is gone or closed to the administrator.
///
/// # Errors
///
/// `404` for a notice of somebody else; database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
pub async fn open(Params(id): Params<i64>, Authenticated(user): Authenticated<AdminUser>) -> laravel::Result<Redirect> {
    let path = match notices::open(&user, id).await? {
        Some(path) => path,
        None => {
            inertia::flash(STATUS_FLASH, trans("admin.notice.record_gone", &[]).await?)?;
            NOTICE_PATH.to_string()
        }
    };
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    Ok(Redirect::to(format!("{prefix}/{path}")))
}
