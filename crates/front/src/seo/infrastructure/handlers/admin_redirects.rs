//! Admin screens "Redirect 301" (`seo_redirect`: list, add, edit, delete, the automatic-redirect switch) and
//! "404 log" (`seo_not_found`: switch, list, delete, start a redirect from a logged address) of the administrator's
//! store.
// @aidlc-unit seo
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-not-found-log
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-story US-SEO-plugin-redirect-source
// @aidlc-adr ADR-seo-redirect-and-not-found
// @aidlc-adr ADR-seo-admin-panel-integration

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::seo::application::config::{keys, settings};
use crate::seo::application::redirects::{self, ManualRedirect, RedirectRecord, RedirectRule};
use crate::seo::application::registry::registry;
use crate::seo::application::settings::save;
use crate::seo::application::{not_found_log, url_lifecycle};
use crate::seo::domain::path::{MAX_PATH_LEN, is_safe_local_path};

/// Rows per page of both lists.
const PER_PAGE: u64 = 20;
/// Configuration code of the automatic-redirect switch (as in S-Cart PHP).
const REDIRECT_CODE: &str = "seo_redirect";
/// Configuration code of the 404 log switch.
const NOT_FOUND_CODE: &str = "seo_not_found";

/// List state of the redirect screen.
#[laravel::query]
pub struct RedirectQuery {
    q: Option<String>,
    page: Option<u64>,
    edit: Option<i64>,
    from: Option<String>,
}

/// A redirect row with the label of its source.
#[derive(Debug, Serialize)]
struct RedirectView {
    #[serde(flatten)]
    row: RedirectRecord,
    source_label: String,
}

/// Label shown for a redirect source: none for manual ones, the platform's or the plugin's label, else the code.
async fn source_label(source: &str) -> String {
    match source {
        "" | "manual" => String::new(),
        "auto" => "admin.seo_redirect.source_auto".to_string(),
        "import" => "admin.seo_redirect.source_import".to_string(),
        other => registry()
            .await
            .redirect_sources()
            .iter()
            .find(|(code, _)| code == other)
            .map_or_else(|| other.to_string(), |(_, label)| label.clone()),
    }
}

/// The "Redirect 301" screen.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn redirects_index(Query(query): Query<RedirectQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let store = scope.store();
    let search = query.q.clone().unwrap_or_default();
    let page = query.page.unwrap_or(1).max(1);
    let (rows, total) = redirects::list(store, &search, page, PER_PAGE).await?;
    let mut views = Vec::with_capacity(rows.len());
    for row in rows {
        let source_label = source_label(&row.source).await;
        views.push(RedirectView { row, source_label });
    }
    let editing = match query.edit {
        Some(id) => redirects::find(store, id).await?,
        None => None,
    };
    // WHY: the 404 log opens this screen with a logged address; only a safe local path is prefilled.
    let prefill = query
        .from
        .as_deref()
        .filter(|from| is_safe_local_path(from))
        .map(str::to_string);
    Ok(inertia::render(
        "front::seo/Redirects",
        props! {
            "rows" => views,
            "total" => total,
            "page" => page,
            "perPage" => PER_PAGE,
            "search" => search,
            "editMissing" => query.edit.is_some() && editing.is_none(),
            "editing" => editing,
            "prefillFrom" => prefill,
            "autoRedirect" => url_lifecycle::auto_redirect_enabled(store).await,
            "limits" => props! { "path" => MAX_PATH_LEN },
        },
    ))
}

/// A redirect as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct RedirectForm {
    #[serde(default)]
    #[validate(max_length(2000))]
    from: Option<String>,
    #[serde(default)]
    #[validate(max_length(2000))]
    to: Option<String>,
    #[serde(default)]
    code: Option<i32>,
    #[serde(default)]
    status: Option<bool>,
}

impl RedirectForm {
    /// The service input.
    fn input(&self) -> ManualRedirect {
        ManualRedirect {
            from: self.from.clone().unwrap_or_default(),
            to: self.to.clone().unwrap_or_default(),
            code: self.code.unwrap_or(301),
            active: self.status.unwrap_or(true),
        }
    }
}

/// Saves the form as redirect `id` (or a new one) and goes back to the list.
async fn save_redirect(scope: &AdminStore, id: Option<i64>, form: &RedirectForm) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    match redirects::save_manual(scope.store(), id, &form.input()).await? {
        Ok(_) => {
            let message = if id.is_some() {
                "action.update_success"
            } else {
                "action.create_success"
            };
            inertia::flash(STATUS_FLASH, labels.get(message, &[]))?;
            Ok(Redirect::to(route!(redirects_index)?))
        }
        Err(problems) => {
            let mut errors = InvalidInput::new();
            for (field, rule) in problems {
                let key = match rule {
                    RedirectRule::Required => "admin.front_admin.rule.required",
                    RedirectRule::NotLocalPath => "admin.seo_redirect.rule.from_local",
                    RedirectRule::NotATarget => "admin.seo_redirect.rule.to_target",
                    RedirectRule::Taken => "admin.seo_redirect.rule.from_taken",
                    RedirectRule::SameAsSource => "admin.seo_redirect.rule.same",
                    RedirectRule::NotACode => "admin.seo_redirect.rule.code",
                };
                errors.add(field, labels.get(key, &[]));
            }
            Err(errors.into())
        }
    }
}

/// Adds a redirect.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn redirects_store(scope: AdminStore, Valid(form): Valid<RedirectForm>) -> laravel::Result<Redirect> {
    save_redirect(&scope, None, &form).await
}

/// Changes redirect `id` of the administrator's store.
///
/// # Errors
///
/// `404` for a redirect of another store; field errors; database failures.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn redirects_update(
    Params(id): Params<i64>,
    scope: AdminStore,
    Valid(form): Valid<RedirectForm>,
) -> laravel::Result<Redirect> {
    if redirects::find(scope.store(), id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    save_redirect(&scope, Some(id), &form).await
}

/// A row to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct RowDeletion {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    all: Option<bool>,
}

/// Deletes a redirect of the administrator's store.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn redirects_destroy(scope: AdminStore, Valid(form): Valid<RowDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    if let Some(id) = form.id {
        redirects::delete(scope.store(), id).await?;
        inertia::flash(STATUS_FLASH, labels.get("action.delete_success", &[]))?;
    }
    Ok(Redirect::to(route!(redirects_index)?))
}

/// A switch of a screen.
#[laravel::input]
#[validate(authenticated)]
pub struct SwitchForm {
    #[serde(default)]
    enabled: Option<bool>,
}

/// Switches the automatic redirect on alias change on or off.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub async fn redirects_auto(scope: AdminStore, Valid(form): Valid<SwitchForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let value = if form.enabled.unwrap_or(false) { "1" } else { "0" };
    save(
        scope.store(),
        REDIRECT_CODE,
        &[(keys::AUTO_REDIRECT.to_string(), value.to_string())],
    )
    .await?;
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(redirects_index)?))
}

/// List state of the 404 log.
#[laravel::query]
pub struct NotFoundQuery {
    q: Option<String>,
    page: Option<u64>,
    sort: Option<String>,
}

/// The "404 log" screen.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub async fn not_found_index(Query(query): Query<NotFoundQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let store = scope.store();
    let search = query.q.clone().unwrap_or_default();
    let page = query.page.unwrap_or(1).max(1);
    let by_last = query.sort.as_deref() == Some("last");
    let (rows, total) = not_found_log::list(store, &search, by_last, page, PER_PAGE).await?;
    Ok(inertia::render(
        "front::seo/NotFoundLog",
        props! {
            "rows" => rows,
            "total" => total,
            "page" => page,
            "perPage" => PER_PAGE,
            "search" => search,
            "sort" => if by_last { "last" } else { "hits" },
            "enabled" => settings(store).await.on_when_one(keys::LOG_404),
            "redirectUrl" => route!(redirects_index)?,
        },
    ))
}

/// Switches the 404 log on or off.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub async fn not_found_switch(scope: AdminStore, Valid(form): Valid<SwitchForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let value = if form.enabled.unwrap_or(false) { "1" } else { "0" };
    save(
        scope.store(),
        NOT_FOUND_CODE,
        &[(keys::LOG_404.to_string(), value.to_string())],
    )
    .await?;
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(not_found_index)?))
}

/// Deletes one logged address, or all of them (`all`), of the administrator's store.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub async fn not_found_destroy(scope: AdminStore, Valid(form): Valid<RowDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    if form.all.unwrap_or(false) {
        not_found_log::remove(scope.store(), None).await?;
    } else if let Some(id) = form.id {
        not_found_log::remove(scope.store(), Some(id)).await?;
    }
    inertia::flash(STATUS_FLASH, labels.get("action.delete_success", &[]))?;
    Ok(Redirect::to(route!(not_found_index)?))
}
