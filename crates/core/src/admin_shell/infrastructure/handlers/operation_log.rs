//! "Log access" screen (`core::security/OperationLog`, S-Cart PHP `AdminLogList`): who changed what in the admin area,
//! and what was refused. Whoever is allowed on the screen reads it; the submitted fields hold data of customers, so only
//! administrators see them, and only administrators delete rows.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware
// @aidlc-adr ADR-admin-shell-list-form-protocol

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;

use super::auth::STATUS_FLASH;
use crate::admin_shell::application::operation_log::{self, LIST, LogRow};
use crate::admin_shell::application::translator::{trans, translator};
use crate::admin_shell::domain::list_query::ListParams;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::application::manage::Actor;
use crate::rbac::infrastructure::handlers::common::{StateView, columns, search_texts};

/// List state, from the query string.
#[laravel::query]
pub struct LogQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
}

/// Rows to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct LogDeletion {
    #[validate(required, max_items(100))]
    ids: Vec<i64>,
}

/// A row as the page receives it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LogView {
    id: i64,
    user_id: String,
    username: Option<String>,
    method: String,
    path: String,
    /// `done`, `invalid`, `denied`, `failed` or `interrupted`; `None` for a row another program wrote.
    result: Option<String>,
    /// Why the request was refused, as a code.
    reason: Option<String>,
    /// Submitted fields; `None` when the reader is not an administrator.
    data: Option<Value>,
    ip: String,
    user_agent: Option<String>,
    created_at: String,
}

impl LogView {
    /// `row` for a reader who may see the submitted fields, or not.
    fn new(row: LogRow, with_data: bool) -> Self {
        let input: Value = serde_json::from_str(&row.input).unwrap_or(Value::Null);
        let text = |name| input.get(name).and_then(Value::as_str).map(str::to_owned);
        let (result, reason) = (text("result"), text("reason"));
        // WHY the whole content without a result: such a row was written by another program sharing the table.
        let data = if result.is_some() {
            input.get("data").cloned()
        } else {
            Some(input)
        };
        Self {
            id: row.id,
            user_id: row.user_id,
            username: row.username,
            method: row.method,
            path: row.path,
            result,
            reason,
            data: data.filter(|_| with_data),
            ip: row.ip,
            user_agent: row.user_agent,
            created_at: row.created_at,
        }
    }
}

/// The screen, newest rows first.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub async fn index(
    Query(params): Query<LogQuery>,
    Authenticated(user): Authenticated<AdminUser>,
) -> laravel::Result<Page> {
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let administrator = Actor::of(&user).await?.administrator;
    let labels = translator().await?;
    let rows = operation_log::list(&query)
        .await?
        .map(|row| LogView::new(row, administrator))
        .with_query_string();
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "core::security/OperationLog",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "administrator" => administrator,
        },
    ))
}

/// Deletes rows. The deletion is recorded like every write, with the ids.
///
/// # Errors
///
/// `403` for anyone but an administrator; database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub async fn destroy(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<LogDeletion>,
) -> laravel::Result<Redirect> {
    if !Actor::of(&user).await?.administrator {
        tracing::info!(admin = %user.id, "deletion of operation log rows refused: not an administrator");
        return Err(laravel::abort(403));
    }
    let deleted = operation_log::delete(&form.ids).await?;
    tracing::info!(admin = %user.id, deleted, "operation log rows deleted");
    let count = deleted.to_string();
    inertia::flash(STATUS_FLASH, trans("admin.log.deleted", &[("count", &count)]).await?)?;
    Ok(Redirect::back())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored row holding `input`.
    fn row(input: &str) -> LogRow {
        LogRow {
            id: 1,
            user_id: "AU-1".into(),
            username: None,
            method: "POST".into(),
            path: "/x".into(),
            ip: "127.0.0.1".into(),
            user_agent: None,
            input: input.into(),
            created_at: String::new(),
        }
    }

    #[test]
    fn a_row_written_by_another_program_still_shows() {
        let view = LogView::new(row(r#"{"component":"x"}"#), true);
        assert_eq!(
            (view.result, view.data),
            (None, Some(serde_json::json!({ "component": "x" })))
        );
        assert_eq!(LogView::new(row("not json"), true).data, Some(Value::Null));
    }

    #[test]
    fn the_submitted_fields_are_kept_from_other_readers() {
        let stored = r#"{"result":"done","data":{"email":"a@example.test"}}"#;
        assert!(LogView::new(row(stored), true).data.is_some());
        let view = LogView::new(row(stored), false);
        assert_eq!((view.result.as_deref(), view.data), (Some("done"), None));
        assert!(LogView::new(row(r#"{"component":"x"}"#), false).data.is_none());
    }
}
