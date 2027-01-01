//! The operation log of the admin area (S-Cart PHP `LogOperation`): one row for every request of a signed-in
//! administrator that is not a plain read, written once it is answered, and one for every refused request, reads
//! included. Routes of every crate and compiled-in plugin pass through it (`mount_admin`), so none has to ask for it.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laravel::auth::Auth;
use laravel::context::Context;
use laravel::event::{Event, listener};
use laravel::http::{Next, Request, Response, UploadedFile, middleware};
use laravel::rate_limit::{self, Limit};
use laravel::validation::InvalidInput;
use serde_json::{Map, Value, json};

use super::models::AdminUser;
use crate::admin_shell::application::operation_log::{Entry, record, secret_names};
use crate::admin_shell::domain::operation_log::{MASK, MAX_TEXT, OperationResult, SecretNames, clean_text, row_input};
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::rbac::AdminAccessDenied;
use crate::rbac::infrastructure::denial::Refused;

/// Admin path below the prefix of the free settings, whose value may be anything.
const FREE_SETTINGS: &str = "/config/custom";
/// Path of the webhook forms.
const WEBHOOKS: &str = "/api_webhook";
/// Refused requests recorded per minute and administrator; the application log has every one.
const REFUSALS_PER_MINUTE: u32 = 60;

/// Whether the site records operations.
fn enabled() -> bool {
    laravel::config().section::<CoreConfig>().admin_log
}

/// What a request submitted, filled in while it is handled.
#[derive(Debug, Clone, Default)]
struct Submitted(Arc<Mutex<Map<String, Value>>>);

impl Submitted {
    /// The fields so far.
    fn fields(&self) -> MutexGuard<'_, Map<String, Value>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The row of a request that is being handled. Dropped before the request was answered — the client left, the time was
/// up — it is written all the same: leaving early must not be a way around the log.
struct Unanswered(Option<(Entry, Submitted)>);

impl Unanswered {
    /// Writes the row now that the request ended with `result`.
    async fn answered(mut self, result: OperationResult, reason: Option<&str>) {
        if let Some((entry, submitted)) = self.0.take() {
            write(entry, &submitted, result, reason).await;
        }
    }

    /// Leaves the request to the listener of refusals.
    fn forget(mut self) {
        self.0 = None;
    }
}

impl Drop for Unanswered {
    /// Hands the row of an unanswered request to a background task.
    fn drop(&mut self) {
        let Some((entry, submitted)) = self.0.take() else {
            return;
        };
        // WHY: outside the application there is nothing to write with, and a panic here would abort the process.
        if Context::current().is_none() {
            return;
        }
        let row = async move {
            write(entry, &submitted, OperationResult::Interrupted, None).await;
            Ok(())
        };
        if let Err(error) = laravel::task::background(row) {
            tracing::error!(%error, "operation of an unanswered request not recorded");
        }
    }
}

/// Masks the fields and writes the row. Without the list of secrets the fields are left out: a row may lack something,
/// never show a password.
async fn write(mut entry: Entry, submitted: &Submitted, result: OperationResult, reason: Option<&str>) {
    let mut fields = std::mem::take(&mut *submitted.fields());
    if entry.path.contains(FREE_SETTINGS)
        && let Some(value) = fields.get_mut("value")
    {
        *value = Value::from(MASK);
    }
    // WHY: receivers such as chat services put their password in the address.
    if entry.path.contains(WEBHOOKS)
        && let Some(url) = fields.get_mut("url")
    {
        *url = Value::from(MASK);
    }
    let extra = laravel::config().section::<CoreConfig>().admin_log_except.clone();
    let data = match secret_names(&extra, &fields).await {
        Ok(names) => names.scrub(&fields),
        Err(error) => {
            tracing::error!(%error, "submitted fields not recorded: the list of secrets is unavailable");
            json!({ "_unavailable": true })
        }
    };
    entry.input = row_input(result, reason, data);
    record(entry).await;
}

/// Records the writes of a signed-in administrator once they are answered. The row never changes the answer: when it
/// cannot be written, the failure is logged.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
#[middleware]
pub async fn record_operation(auth: Auth<AdminUser>, request: Request, next: Next) -> Response {
    if request.method().is_safe() || !enabled() {
        return next.run(request).await;
    }
    // WHY before the handler: signing out leaves nobody to name.
    let Ok(Some(user)) = auth.user().await else {
        return next.run(request).await;
    };
    let stopped = stopped_before_the_screen(&user, request.path());
    recorded(&user, request, next, stopped).await
}

/// Runs the request of `user` and records it, a read as well: the administrators' API calls this for every request, the
/// screens only for writes. `stopped` is why nothing of the request reaches its handler, when that is known beforehand.
///
/// AI-DLC: unit admin-shell · story US-CMP-api-admin-access-log
pub(crate) async fn recorded(
    user: &AdminUser,
    mut request: Request,
    next: Next,
    stopped: Option<&'static str>,
) -> Response {
    if !enabled() {
        return next.run(request).await;
    }
    let submitted = Submitted::default();
    let copy = submitted.clone();
    // WHY a transform: it sees the fields when the handler reads them, so the body is not read for the log.
    request.transform_input(move |fields| copy.fields().extend(fields.clone()));
    request.extensions_mut().insert(submitted.clone());
    let row = Unanswered(Some((entry_of(&request, user.id.to_string()), submitted)));
    let response = next.run(request).await;
    if response.extensions().get::<Refused>().is_some() {
        row.forget();
    } else if let Some(reason) = stopped {
        row.answered(OperationResult::Denied, Some(reason)).await;
    } else {
        row.answered(result_of(&response), None).await;
    }
    response
}

/// Records a request of `user` that was refused before anything was asked of it.
///
/// AI-DLC: unit admin-shell · story US-CMP-api-admin-access-log
pub(crate) async fn record_denied(user: &AdminUser, request: &Request, reason: &str) {
    if enabled() {
        let input = row_input(OperationResult::Denied, Some(reason), json!({}));
        record(Entry {
            input,
            ..entry_of(request, user.id.to_string())
        })
        .await;
    }
}

/// Why nothing `user` posts to `path` reaches its screen: a locked account is signed out, and one that must choose a new
/// password may only do that or sign out. Both are answered with a redirect, like a write that was done.
fn stopped_before_the_screen(user: &AdminUser, path: &str) -> Option<&'static str> {
    if !user.is_active() {
        return Some("account_locked");
    }
    let allowed = ["/auth/change-password", "/auth/logout"]
        .iter()
        .any(|end| path.ends_with(end));
    (user.must_change_password() && !allowed).then_some("password_change_required")
}

/// The files of the two upload forms of the core.
#[laravel::input]
#[validate(anyone)]
struct Uploads {
    file: Option<UploadedFile>,
    package: Option<UploadedFile>,
}

/// Notes the name and size of uploaded files for the operation log: the framework keeps files apart from the fields. It
/// runs after the authorization, so nobody makes the server receive a file they may not upload.
///
/// # Errors
///
/// The form cannot be read (too large, cut off), as the handler would answer.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
#[middleware]
pub async fn note_uploads(mut request: Request, next: Next) -> laravel::Result<Response> {
    let multipart = request
        .header("content-type")
        .is_some_and(|kind| kind.to_ascii_lowercase().starts_with("multipart/form-data"));
    let Some(submitted) = request.extension::<Submitted>().cloned().filter(|_| multipart) else {
        return Ok(next.run(request).await);
    };
    request.load_input().await?;
    let files: Vec<Value> = match request.validate::<Uploads>().await {
        Ok(uploads) => [uploads.file, uploads.package]
            .into_iter()
            .flatten()
            .map(|file| json!({ "name": clean_text(file.client_name(), MAX_TEXT), "size": file.size() }))
            .collect(),
        Err(_) => Vec::new(),
    };
    let note = if files.is_empty() {
        // WHY: a plugin may call its file anything; that a form with files came, and how large, is still known.
        json!({ "form_size": request.header("content-length").and_then(|size| size.parse::<u64>().ok()) })
    } else {
        Value::Array(files)
    };
    submitted.fields().insert("_upload".to_owned(), note);
    Ok(next.run(request).await)
}

/// Who asks for what, from where; the content is filled in once the request is answered.
fn entry_of(request: &Request, user_id: String) -> Entry {
    let extra = laravel::config().section::<CoreConfig>().admin_log_except.clone();
    let route = request.current_route();
    Entry {
        user_id,
        method: request.method().as_str().to_owned(),
        path: SecretNames::new(&extra, []).scrub_path(request.path(), route.map(|route| route.uri())),
        ip: request.ip().to_string(),
        user_agent: request.header("user-agent").unwrap_or_default().to_owned(),
        input: String::new(),
    }
}

/// How the write ended, from the error the response was made of.
fn result_of(response: &Response) -> OperationResult {
    let Some(error) = response.error() else {
        // WHY the status too: a handler may answer an error page itself.
        let status = response.status();
        let failed = status.is_client_error() || status.is_server_error();
        return OperationResult::of(failed.then_some(status.as_u16()));
    };
    if error.is::<InvalidInput>() {
        return OperationResult::Invalid;
    }
    OperationResult::of(Some(error.status().as_u16()))
}

/// Path of the admin home.
fn admin_home() -> String {
    normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix)
}

/// Records a request the authorization refused. A guest has no account to name and leaves no row.
///
/// # Errors
///
/// The cache counting the refusals fails.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
#[listener]
pub async fn record_refusal(event: Event<AdminAccessDenied>) -> laravel::Result<()> {
    let Some(user_id) = event.admin_id.clone().filter(|_| enabled()) else {
        return Ok(());
    };
    // WHY: opening the admin home without the dashboard permission leads to a page of its own, at every sign-in; nobody
    // was kept from anything.
    if event.method == "GET" && event.reason == "no_permission" && event.path == admin_home() {
        return Ok(());
    }
    let counter = format!("gp247:operation-log:refused:{user_id}");
    if rate_limit::attempt(&counter, Limit::per_minute(REFUSALS_PER_MINUTE))
        .await?
        .is_err()
    {
        return Ok(());
    }
    record(Entry {
        user_id,
        method: event.method.clone(),
        path: event.path.clone(),
        ip: event.ip.clone(),
        user_agent: event.user_agent.clone(),
        input: row_input(OperationResult::Denied, Some(&event.reason), json!({})),
    })
    .await;
    Ok(())
}
