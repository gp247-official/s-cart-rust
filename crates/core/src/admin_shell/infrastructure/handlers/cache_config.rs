//! "Performance & cache" screen (`core::system/CacheConfig`, S-Cart PHP `PerformanceCacheScreen`): where the cache lives,
//! whether it answers, and the buttons having what crates keep in it read again.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-performance-cache-screen
// @aidlc-story US-AUI-cache-config-hardening
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use laravel::config::cache::StoreConfig;
use laravel::container::Inject;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::task;
use laravel::validation::invalid;
use serde::Serialize;

use super::auth::STATUS_FLASH;
use super::system_alerts::text_of;
use crate::admin_shell::application::cache_actions::CacheActions;
use crate::admin_shell::application::system_alerts::CHECK_TIMEOUT;
use crate::admin_shell::application::translator::{trans, translator};
use crate::admin_shell::domain::system_alert::{AlertLevel, Finding};
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::application::access::AdminAccess;
use crate::system_cli::HealthChecks;

/// Checks whose state the screen shows.
const CHECKS: [&str; 3] = ["cache_connection", "cache_store", "content_cache"];

/// Which button was pressed.
#[laravel::input]
#[validate(authenticated)]
pub struct ActionForm {
    #[validate(required, max_length(100))]
    action: String,
}

/// A button as the screen shows it.
#[derive(Debug, Serialize)]
struct ActionView {
    key: &'static str,
    label: String,
    hint: String,
}

/// State of a cache check.
#[derive(Debug, Serialize)]
struct StatusView {
    key: &'static str,
    level: AlertLevel,
    message: String,
    /// Technical explanation in English, for administrators only.
    detail: Option<String>,
}

/// The screen.
///
/// # Errors
///
/// The checks or the translations cannot be resolved.
///
/// AI-DLC: unit admin-shell · story US-AUI-performance-cache-screen
pub async fn index(
    Authenticated(user): Authenticated<AdminUser>,
    actions: Inject<CacheActions>,
) -> laravel::Result<Page> {
    let access = AdminAccess::for_user(Some(&user)).await?;
    let administrator = access.can_view().is_some_and(|can| can.administrator);
    let labels = translator().await?;
    let config = laravel::config();
    let store = config.cache.stores.get(&config.cache.default);
    let driver = store
        .map_or(config.cache.default.as_str(), StoreConfig::driver)
        .to_owned();
    let checks = laravel::resolve::<HealthChecks>().await?;
    let mut statuses = Vec::new();
    for name in CHECKS {
        let Some(check) = checks.iter().find(|check| check.name() == name) else {
            continue;
        };
        // WHY not the kept finding: the screen is opened to see whether the cache answers now.
        let report = task::timeout(CHECK_TIMEOUT, check.run())
            .await
            .ok()
            .and_then(Result::ok);
        let finding = Finding::new(name, report, 0);
        statuses.push(StatusView {
            key: name,
            level: finding.level,
            message: if finding.level == AlertLevel::Unchecked {
                labels.get("admin.cache.status_check_failed", &[])
            } else {
                text_of(&finding, &labels)
            },
            detail: Some(finding.detail).filter(|detail| administrator && !detail.is_empty()),
        });
    }
    let buttons: Vec<ActionView> = actions
        .list()
        .into_iter()
        .map(|action| ActionView {
            key: action.key,
            label: labels.get(action.label, &[]),
            hint: labels.get(action.hint, &[]),
        })
        .collect();
    Ok(inertia::render(
        "core::system/CacheConfig",
        props! { "driver" => driver, "statuses" => statuses, "actions" => buttons },
    ))
}

/// Presses a button.
///
/// # Errors
///
/// A validation error on `action` for an unknown button, or when it could not be done (the reason goes to the log).
///
/// AI-DLC: unit admin-shell · story US-AUI-performance-cache-screen
pub async fn run(actions: Inject<CacheActions>, Valid(form): Valid<ActionForm>) -> laravel::Result<Redirect> {
    let Some(action) = actions.get(&form.action) else {
        invalid!(action => trans("admin.cache.action_unknown", &[]).await?);
    };
    if let Err(error) = (action.run)().await {
        tracing::error!(action = action.key, error = %format!("{error:#}"), "cache action failed");
        invalid!(action => trans("admin.cache.action_failed", &[]).await?);
    }
    inertia::flash(STATUS_FLASH, trans("admin.cache.action_done", &[]).await?)?;
    Ok(Redirect::back())
}
