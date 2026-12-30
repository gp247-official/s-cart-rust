//! Theme screens (`front::theme/Index`, `front::theme/Settings`; US-FADM-005, US-FADM-template-customize-entry):
//! the installed templates with the one the store uses first, the choice of the store's template, and the
//! settings page of that template built from its manifest. Administrators only (route rule).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-005
// @aidlc-story US-FADM-template-customize-entry
// @aidlc-adr ADR-front-admin-store-template-selection
// @aidlc-adr ADR-front-admin-theme-options-storage

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use super::common::field_errors;
use crate::front_admin::application::themes;

/// The theme screen: every installed template and what it lets the store owner change.
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
pub async fn index(scope: AdminStore) -> laravel::Result<Page> {
    Ok(inertia::render(
        "front::theme/Index",
        props! { "templates" => themes::cards(scope.store()).await? },
    ))
}

/// Empty body of the template switch.
#[laravel::input]
#[validate(authenticated)]
pub struct UseTemplate {}

/// Makes template `key` the template of the administrator's store.
///
/// # Errors
///
/// A field error when `key` is not installed; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-005
pub async fn use_template(
    Params(key): Params<String>,
    scope: AdminStore,
    Valid(_form): Valid<UseTemplate>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    if let Err(rule) = themes::use_for_store(scope.store(), &key).await? {
        let mut errors = InvalidInput::new();
        errors.add("template", super::common::rule_message(&rule, &labels));
        return Err(errors.into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(index)?))
}

/// The settings page of template `key`; another template (or one without options) goes back to the theme screen
/// with a notice.
///
/// # Errors
///
/// Database, configuration or container failures.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
pub async fn edit(Params(key): Params<String>, scope: AdminStore) -> laravel::Result<laravel::http::Response> {
    match themes::settings(scope.store(), &key).await? {
        Some(settings) => Ok(inertia::render("front::theme/Settings", props! { "theme" => settings }).into_response()),
        None => {
            let labels = translator().await?;
            inertia::flash(
                STATUS_FLASH,
                labels.get("admin.template.no_customize", &[("name", &key)]),
            )?;
            Ok(Redirect::to(route!(index)?).into_response())
        }
    }
}

/// Option values as the settings form posts them.
#[laravel::input]
#[validate(authenticated)]
pub struct ThemeOptionsForm {
    #[serde(default)]
    #[validate(max_items(200))]
    options: BTreeMap<String, Option<String>>,
}

/// Saves the option values of template `key` for the administrator's store.
///
/// # Errors
///
/// `404` when `key` is not the store's template with options; field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
pub async fn update(
    Params(key): Params<String>,
    scope: AdminStore,
    Valid(form): Valid<ThemeOptionsForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    match themes::save(scope.store(), &key, &form.options).await? {
        None => Err(laravel::abort(404)),
        Some(Err(problems)) => Err(field_errors(&problems, &labels).into()),
        Some(Ok(())) => {
            inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
            Ok(Redirect::to(route!(edit, key)?))
        }
    }
}
