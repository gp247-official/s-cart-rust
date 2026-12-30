//! Configuration hub and forms (US-UI-005, US-admin-shell-config-hub-tab-registry): the hub opens the first
//! tab the administrator may open, every registered form is shown and saved at `config/{form}`, scoped to the
//! administrator's store.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-005
// @aidlc-story US-UI-008
// @aidlc-story US-admin-shell-config-hub-tab-registry
// @aidlc-story US-AUI-config-form-secret-write-only
// @aidlc-story US-AUI-core-config-store-scope
// @aidlc-adr ADR-admin-shell-list-form-protocol
// @aidlc-story US-admin-shell-mail-delivery-warning
// @aidlc-adr ADR-admin-shell-mail-test-and-warning

use std::collections::BTreeMap;

use laravel::auth::Auth;
use laravel::container::Inject;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use super::auth::STATUS_FLASH;
use super::mail_test::test_url;
use crate::admin_shell::application::config_form::{save, view};
use crate::admin_shell::application::core_config::{EMAIL, HUB_PATH};
use crate::admin_shell::application::mail_check::{WarningView, warnings_for};
use crate::admin_shell::application::readiness::FormReadiness;
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::application::translator::{Translator, translator};
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::domain::config_form::{FieldProblem, FieldRule};
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::rbac::application::access::AdminAccess;
use crate::rbac::domain::decision::Reason;
use crate::rbac::infrastructure::denial::refuse;

/// A hub tab as the page shows it.
#[derive(Debug, Serialize)]
pub struct TabView {
    /// Tab key.
    pub key: String,
    /// Label.
    pub label: String,
    /// URL of the tab's screen.
    pub url: String,
}

/// Values of a configuration form; a secret listed in `clear` is emptied.
#[laravel::input]
#[validate(authenticated)]
pub struct ConfigSubmit {
    // WHY: an emptied field arrives blank, which the framework reads as null; `None` is saved as "".
    #[serde(default)]
    #[validate(max_items(200), each(max_length(65535)))]
    values: BTreeMap<String, Option<String>>,
    #[serde(default)]
    #[validate(max_items(50))]
    clear: Vec<String>,
}

/// Values of the mail settings, with the administrator's own password.
///
/// AI-DLC: unit admin-shell · story US-UI-005
#[laravel::input]
#[validate(authenticated)]
pub struct MailSubmit {
    #[serde(default)]
    #[validate(max_items(200), each(max_length(65535)))]
    values: BTreeMap<String, Option<String>>,
    #[serde(default)]
    #[validate(max_items(50))]
    clear: Vec<String>,
    // WHY asked again: whoever chooses the mail server reads the password reset links of everybody, so an open session
    // alone must not be enough. The route limits the guesses.
    #[validate(required, current_password)]
    current_password: Password,
}

/// URL of admin path `path`.
fn admin_url(path: &str) -> String {
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    format!("{prefix}/{path}")
}

/// Hub tabs the administrator may open, in order.
///
/// # Errors
///
/// Registry, authentication or translation failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-hub-tab-registry
pub async fn visible_tabs(auth: &Auth<AdminUser>, labels: &Translator) -> laravel::Result<Vec<TabView>> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let user = auth.user().await?;
    let access = AdminAccess::for_user(user.as_ref()).await?;
    let tabs = registry
        .config_tabs()
        .iter()
        .filter(|tab| AdminPath::parse(&tab.path).is_ok_and(|path| access.may_view(&path)))
        .map(|tab| TabView {
            key: tab.key.clone(),
            label: labels.get(&tab.label, &[]),
            url: admin_url(&tab.path),
        })
        .collect();
    Ok(tabs)
}

/// The hub: the first tab the administrator may open, or the logged refusal page when there is none.
///
/// # Errors
///
/// Registry, authentication or translation failures; a guest is refused with `403`.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-hub-tab-registry
pub async fn hub(auth: Auth<AdminUser>, request: Request) -> laravel::Result<Response> {
    let labels = translator().await?;
    let tabs = visible_tabs(&auth, &labels).await?;
    if let Some(tab) = tabs.into_iter().next() {
        return Ok(Redirect::to(tab.url).into_response());
    }
    // WHY: the fence let the hub path through, so the refusal is recorded here like any other (log + event).
    let user = auth.user().await?;
    let path = AdminPath::parse(HUB_PATH).ok();
    refuse(&request, user.as_ref(), path.as_ref(), &Reason::NoPermission).await
}

/// Form `form` with the values in force for the administrator's store.
///
/// # Errors
///
/// `404` for a form no crate registered; configuration or translation failures.
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub async fn show(
    Params(form): Params<String>,
    store: AdminStore,
    auth: Auth<AdminUser>,
    readiness: Inject<FormReadiness>,
) -> laravel::Result<Page> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let Some(spec) = registry.config_form(&form) else {
        return Err(laravel::abort(404));
    };
    let labels = translator().await?;
    let tabs = visible_tabs(&auth, &labels).await?;
    let view = view(spec, &store).await?;
    let mail = if form == EMAIL {
        Some(mail_panel(&store, &auth, &labels).await?)
    } else {
        None
    };
    Ok(inertia::render(
        "core::config/Form",
        props! {
            "mail" => mail,
            "form" => view,
            "readiness" => readiness.of(&form, store.store(), &labels).await,
            "tabs" => tabs,
            "active" => form,
            "secretLabels" => props! {
                "saved" => labels.get("admin.config.secret_saved", &[]),
                "notSet" => labels.get("admin.config.secret_not_set", &[]),
                "clear" => labels.get("admin.config.secret_clear", &[]),
                "clearConfirm" => labels.get("admin.config.secret_clear_confirm", &[]),
                "keep" => labels.get("admin.config.secret_keep_placeholder", &[]),
            },
            "globalHint" => labels.get("admin.config.global_hint", &[]),
        },
    ))
}

/// What the Email & SMTP tab shows below its form: the warnings of the store, and where and to whom a test mail goes.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-delivery-warning
#[derive(Debug, Serialize)]
pub struct MailPanelView {
    /// Warnings, most urgent first (none: mail goes out).
    pub warnings: Vec<WarningView>,
    /// URL of the test-mail action.
    #[serde(rename = "testUrl")]
    pub test_url: String,
    /// Default recipient of the test mail: the administrator's own address.
    #[serde(rename = "adminEmail")]
    pub admin_email: String,
}

/// The Email & SMTP panel of `store`, with no SMTP setting in it (the form already carries what may be shown).
async fn mail_panel(store: &AdminStore, auth: &Auth<AdminUser>, labels: &Translator) -> laravel::Result<MailPanelView> {
    let warnings = warnings_for(store.store())
        .await?
        .into_iter()
        .map(|warning| {
            let text = labels.get(&format!("admin.mail_warning.{}", warning.key()), &[]);
            WarningView::new(warning, text)
        })
        .collect();
    let admin_email = auth.user().await?.map(|user| user.email).unwrap_or_default();
    Ok(MailPanelView {
        warnings,
        test_url: test_url(),
        admin_email,
    })
}

/// Saves form `form` for the administrator's store, all or nothing.
///
/// # Errors
///
/// `404` for an unregistered form and for the mail settings; field errors on `values.<key>`; database or cache failures.
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub async fn update(
    Params(form): Params<String>,
    store: AdminStore,
    Valid(submit): Valid<ConfigSubmit>,
) -> laravel::Result<Redirect> {
    // WHY: the mail settings have their own route, which asks for the password. The permission fence already refuses an
    // address written another way (`%65mail`); should one ever get past it, this route must not save them.
    if form == EMAIL {
        return Err(laravel::abort(404));
    }
    save_form(&form, &store, submit.values, &submit.clear).await
}

/// Saves the mail settings for the administrator's store, once the administrator typed their own password again.
///
/// # Errors
///
/// A wrong password on `current_password`; otherwise as [`update`].
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub async fn update_mail(store: AdminStore, Valid(submit): Valid<MailSubmit>) -> laravel::Result<Redirect> {
    save_form(EMAIL, &store, submit.values, &submit.clear).await
}

/// Saves the submitted values of form `form` and goes back to it.
async fn save_form(
    form: &str,
    store: &AdminStore,
    values: BTreeMap<String, Option<String>>,
    clear: &[String],
) -> laravel::Result<Redirect> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let Some(spec) = registry.config_form(form) else {
        return Err(laravel::abort(404));
    };
    let labels = translator().await?;
    let values: BTreeMap<String, String> = values
        .into_iter()
        .map(|(key, value)| (key, value.unwrap_or_default()))
        .collect();
    if let Err(problems) = save(spec, store, &values, clear).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.setting_saved", &[]))?;
    Ok(Redirect::back())
}

/// Translated error of every refused field, on `values.<key>`.
fn field_errors(problems: &[FieldProblem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for problem in problems {
        errors.add(format!("values.{}", problem.key), rule_message(problem.rule, labels));
    }
    errors
}

/// Message of a broken rule.
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub fn rule_message(rule: FieldRule, labels: &Translator) -> String {
    match rule {
        FieldRule::TooLong { max } => labels.get("admin.config.rule.too_long", &[("max", &max.to_string())]),
        FieldRule::NotANumber => labels.get("admin.config.rule.not_a_number", &[]),
        FieldRule::OutOfRange { min, max } => labels.get(
            "admin.config.rule.out_of_range",
            &[("min", &min.to_string()), ("max", &max.to_string())],
        ),
        FieldRule::NotAnOption => labels.get("admin.config.rule.not_an_option", &[]),
        FieldRule::NotAnEmail => labels.get("admin.config.rule.not_an_email", &[]),
        FieldRule::NotABool => labels.get("admin.config.rule.not_a_bool", &[]),
        FieldRule::NotEncryptable => labels.get("admin.config.rule.not_encryptable", &[]),
        FieldRule::ControlCharacter => labels.get("admin.config.rule.control_character", &[]),
        FieldRule::InternalNetwork => labels.get("admin.config.rule.internal_network", &[]),
        FieldRule::TypeAgain => labels.get("admin.config.rule.type_again", &[]),
    }
}
