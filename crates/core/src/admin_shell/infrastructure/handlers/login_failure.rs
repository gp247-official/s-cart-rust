//! "Login failures" screen (`core::security/LoginFailures`, S-Cart PHP `LoginFailureList`), for administrators only:
//! the failed and blocked sign-ins of the last days, and which groups of accounts are recorded.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-login-failure-list
// @aidlc-adr ADR-admin-shell-operation-log-middleware

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::invalid;

use super::auth::STATUS_FLASH;
use crate::admin_shell::application::login_failures::{self, Filters};
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::application::translator::{trans, translator};
use crate::admin_shell::domain::list_query::search_keyword;
use crate::admin_shell::infrastructure::log_retention::login_failure_days;

/// Filters and page, from the query string; a value that cannot be read leaves its filter out.
#[laravel::query]
pub struct FailureQuery {
    audience: Option<String>,
    ip: Option<String>,
    identity: Option<String>,
    from: Option<String>,
    to: Option<String>,
    page: Option<u64>,
}

/// Groups to record; none is a choice too.
#[laravel::input]
#[validate(authenticated)]
pub struct AudienceForm {
    #[serde(default)]
    #[validate(max_items(50))]
    audiences: Vec<String>,
}

/// The day `text` names.
fn day(text: Option<&str>) -> Option<Date> {
    text?.trim().parse().ok()
}

/// The screen.
///
/// # Errors
///
/// Database, registry or translation failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-list
pub async fn index(Query(params): Query<FailureQuery>) -> laravel::Result<Page> {
    let filters = Filters {
        audience: params.audience.as_deref().and_then(search_keyword),
        ip: params.ip.as_deref().and_then(search_keyword),
        identity: params.identity.as_deref().and_then(search_keyword),
        from: day(params.from.as_deref()),
        to: day(params.to.as_deref()),
    };
    let rows = login_failures::list(&filters, params.page.unwrap_or(1))
        .await?
        .with_query_string();
    let recorded = login_failures::audiences().await?;
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let labels = translator().await?;
    let audiences: Vec<_> = registry
        .password_audiences()
        .iter()
        .map(|audience| {
            serde_json::json!({
                "key": audience.key,
                "label": labels.get(&audience.label, &[]),
                "recorded": recorded.contains(&audience.key),
            })
        })
        .collect();
    Ok(inertia::render(
        "core::security/LoginFailures",
        props! {
            "rows" => rows,
            "filters" => serde_json::json!({
                "audience": filters.audience, "ip": filters.ip, "identity": filters.identity,
                "from": filters.from.map(|day| day.to_string()), "to": filters.to.map(|day| day.to_string()),
            }),
            "audiences" => audiences,
            "keepDays" => login_failure_days(),
        },
    ))
}

/// Saves which groups are recorded.
///
/// # Errors
///
/// A validation error on `audiences` for a group the site does not have; database or cache failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-login-failure-list
pub async fn update(Valid(form): Valid<AudienceForm>) -> laravel::Result<Redirect> {
    if login_failures::save_audiences(&form.audiences).await?.is_err() {
        invalid!(audiences => trans("admin.login_failures.unknown_group", &[]).await?);
    }
    inertia::flash(STATUS_FLASH, trans("admin.login_failures.saved", &[]).await?)?;
    Ok(Redirect::back())
}
