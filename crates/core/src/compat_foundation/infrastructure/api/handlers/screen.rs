//! The API screen of the admin area: what of the API is open, and the applications that may call it.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-admin-switch
// @aidlc-story US-CMP-api-connection-key-hashing
// @aidlc-story US-CMP-api-docs-link-from-admin
// @aidlc-adr ADR-compat-foundation-api-route-seam

use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::admin_shell::application::translator::trans;
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::api_sync::infrastructure::webhook_screen::WebhooksView;
use crate::compat_foundation::application::api::config::ApiConfig;
use crate::compat_foundation::application::api::connections::{
    self, ConnectionInput, ConnectionProblem, is_key, is_name, new_key,
};
use crate::compat_foundation::application::api::switches::{self, ApiState, CORE, FRONT};
use crate::compat_foundation::infrastructure::api::mount::{API_PREFIX, CORE_PREFIX, FRONT_PREFIX};
use crate::compat_foundation::infrastructure::translations::current_locale;
use crate::rbac::application::access::signed_in_administrator;

/// Flash key of a key just made. It waits in the session of the administrator for the page that shows it, and is gone with it.
pub const NEW_KEY_FLASH: &str = "api_key";
/// Languages the guide is written in.
const GUIDE_LANGUAGES: [&str; 3] = ["en", "vi", "ja"];

/// A switch as the screen shows it.
#[derive(Debug, Serialize)]
struct SwitchView {
    name: &'static str,
    label: &'static str,
    on: bool,
    /// Where the routes behind it start, for the switch of a group.
    prefix: Option<String>,
}

/// A switch the owner turned.
#[laravel::input]
#[validate(authenticated)]
pub struct SwitchForm {
    #[validate(required, max_length(100))]
    name: String,
    // WHY required: a request without the value must not close anything.
    #[validate(required)]
    on: Option<bool>,
}

/// A connection to create or change.
#[laravel::input]
#[validate(authenticated)]
pub struct ConnectionForm {
    #[validate(required, max_length(500))]
    description: String,
    #[validate(required, max_length(50))]
    name: String,
    /// Key somebody chose; empty keeps the one stored, or makes one for a new connection.
    #[validate(max_length(128))]
    apikey: Option<String>,
    #[serde(default)]
    make_key: bool,
    expire: Option<Date>,
    #[serde(default)]
    active: bool,
}

/// Address of the API guide in the language of the administrator, English when it is not written in it.
fn guide(locale: &str) -> String {
    let language = GUIDE_LANGUAGES
        .into_iter()
        .find(|known| *known == locale)
        .unwrap_or("en");
    format!("https://gp247.net/{language}/docs/api/about-api-gp247.html")
}

/// Where the routes behind a group switch start.
fn prefix_of(switch: &str) -> Option<String> {
    let prefix = match switch {
        CORE => CORE_PREFIX,
        FRONT => FRONT_PREFIX,
        _ => return None,
    };
    Some(format!("{API_PREFIX}{prefix}"))
}

/// The screen.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
pub async fn show(auth: Auth<AdminUser>) -> laravel::Result<Page> {
    let webhooks = if signed_in_administrator(&auth).await? {
        Some(WebhooksView::read().await?)
    } else {
        None
    };
    let state = ApiState::read().await?;
    let switches: Vec<SwitchView> = state
        .switches()
        .iter()
        .map(|switch| SwitchView {
            name: switch.key,
            label: switch.label,
            on: state.is_on(switch.key),
            prefix: prefix_of(switch.key),
        })
        .collect();
    Ok(inertia::render(
        "core::api/Connections",
        props! {
            "switches" => switches,
            "server_on" => laravel::config().section::<ApiConfig>().mode,
            "connections" => connections::list().await?,
            "webhooks" => webhooks,
            "guide" => guide(current_locale().as_str()),
        },
    ))
}

/// Turns a switch.
///
/// # Errors
///
/// `404` for a switch nobody declared, `409` while the server has the API off; database or cache failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
pub async fn turn(
    Authenticated(admin): Authenticated<AdminUser>,
    Valid(form): Valid<SwitchForm>,
) -> laravel::Result<Redirect> {
    laravel::abort_unless(laravel::config().section::<ApiConfig>().mode, 409)?;
    let on = form.on.unwrap_or(false);
    laravel::abort_unless(switches::turn(&form.name, on).await?, 404)?;
    tracing::info!(admin = %admin.id, switch = %form.name, on, "API switch turned");
    inertia::flash(STATUS_FLASH, trans("admin.setting_saved", &[]).await?)?;
    Ok(Redirect::back())
}

/// The key to store: the one typed, a new one when asked for or needed, or none to keep what is stored.
fn chosen_key(form: &ConnectionForm, new: bool) -> (Option<String>, bool) {
    let typed = form.apikey.as_deref().map(str::trim).filter(|key| !key.is_empty());
    match typed {
        _ if form.make_key => (Some(new_key()), true),
        Some(key) => (Some(key.to_owned()), false),
        None if new => (Some(new_key()), true),
        None => (None, false),
    }
}

/// Saves `form` as a new connection or over the one with `id`.
async fn save(id: Option<i32>, form: ConnectionForm) -> laravel::Result<Redirect> {
    let (key, made) = chosen_key(&form, id.is_none());
    let mut errors = InvalidInput::new();
    if !is_name(&form.name) {
        errors.add("name", trans("admin.api_connection.validate_regex", &[]).await?);
    }
    if key.as_deref().is_some_and(|key| !is_key(key)) {
        errors.add("apikey", trans("admin.api_connection.key_rule", &[]).await?);
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    let input = ConnectionInput {
        description: form.description,
        name: form.name,
        key: key.clone(),
        expire: form.expire,
        active: form.active,
    };
    match connections::save(id, &input).await? {
        Ok(()) => {}
        Err(ConnectionProblem::Gone) => laravel::abort!(404),
        Err(ConnectionProblem::NameTaken) => {
            errors.add("name", trans("admin.api_connection.name_taken", &[]).await?);
            return Err(errors.into());
        }
    }
    if let Some(key) = key.filter(|_| made) {
        inertia::flash(NEW_KEY_FLASH, key)?;
    }
    inertia::flash(STATUS_FLASH, trans("admin.setting_saved", &[]).await?)?;
    Ok(Redirect::back())
}

/// Creates a connection; a key nobody typed is made and shown once.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-connection-key-hashing
pub async fn store(Valid(form): Valid<ConnectionForm>) -> laravel::Result<Redirect> {
    save(None, form).await
}

/// Changes a connection; its key stays unless another one is typed or asked for.
///
/// # Errors
///
/// Field errors, `404`; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-connection-key-hashing
pub async fn update(Params(id): Params<i32>, Valid(form): Valid<ConnectionForm>) -> laravel::Result<Redirect> {
    save(Some(id), form).await
}

/// Removes a connection.
///
/// # Errors
///
/// `404` when it is gone; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-connection-key-hashing
pub async fn destroy(Params(id): Params<i32>) -> laravel::Result<Redirect> {
    laravel::abort_unless(connections::remove(id).await?, 404)?;
    inertia::flash(STATUS_FLASH, trans("admin.setting_saved", &[]).await?)?;
    Ok(Redirect::back())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_opens_in_a_language_it_is_written_in() {
        assert!(guide("vi").contains("/vi/docs/"));
        assert!(guide("fr").contains("/en/docs/"));
    }

    #[test]
    fn only_the_two_groups_name_an_address() {
        assert_eq!(prefix_of(CORE).as_deref(), Some("/api/v2/core"));
        assert_eq!(prefix_of(FRONT).as_deref(), Some("/api/v2/front"));
        assert_eq!(prefix_of("api_enabled"), None);
    }
}
