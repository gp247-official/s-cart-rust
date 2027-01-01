//! The admin screens: an administrator's tokens with how to connect an agent, and the settings of the site.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-access-token
// @aidlc-story US-plugin-mcp-server-connect-guide
// @aidlc-story US-plugin-mcp-server-package-install

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::config_form::{save, view};
use gp247_core::admin_shell::application::translator::{trans, translator};
use gp247_core::admin_shell::domain::admin_path::AdminPath;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::handlers::config::rule_message;
use gp247_core::admin_shell::{AdminStore, AdminUser};
use gp247_core::compat_foundation::application::api::sessions::{ApiClient, OwnedSession};
use gp247_core::compat_foundation::application::api::switches::{ALL, ApiState};
use gp247_core::rbac::application::access::{AdminAccess, signed_in_administrator};
use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{InvalidInput, ValidRequest};
use serde::Serialize;

use super::endpoint::{ENDPOINT, PROBE};
use super::provider::SETTINGS_PATH;
use crate::plugin_mcp_server::application::catalog::{Level, TOOLS, find};
use crate::plugin_mcp_server::application::settings::{self, FORM, McpSettings};
use crate::plugin_mcp_server::application::tokens::{self, NewToken, TOOL, WRITE};

/// Flash key of a token just made. It waits in the session of the administrator for the page that shows it, and is gone with it.
pub const NEW_TOKEN_FLASH: &str = "mcp_token";
/// Longest name of a token.
const NAME_MAX: usize = 100;

/// A token as the screen shows it.
#[derive(Debug, Serialize)]
struct TokenView {
    id: String,
    name: String,
    owner: String,
    write: bool,
    /// Tools it is limited to; none for all.
    tools: Vec<String>,
    created_at: Option<String>,
    expires_at: Option<String>,
    last_used_at: Option<String>,
    expired: bool,
}

impl std::convert::From<OwnedSession> for TokenView {
    fn from(token: OwnedSession) -> Self {
        Self {
            write: token.abilities.iter().any(|ability| ability == WRITE),
            tools: token
                .abilities
                .iter()
                .filter_map(|ability| ability.strip_prefix(TOOL).map(str::to_owned))
                .collect(),
            id: token.id,
            name: token.name.unwrap_or_default(),
            owner: token.owner_name,
            created_at: token.created_at,
            expires_at: token.expires_at,
            last_used_at: token.last_used_at,
            expired: token.expired,
        }
    }
}

/// A tool to limit a token to.
#[derive(Debug, Serialize)]
struct ToolView {
    name: &'static str,
    write: bool,
}

/// The tokens of the administrator, or of everybody for one who watches over the site, and how to connect an agent.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
pub async fn tokens(Authenticated(user): Authenticated<AdminUser>, auth: Auth<AdminUser>) -> laravel::Result<Page> {
    let settings = McpSettings::read().await?;
    let administrator = signed_in_administrator(&auth).await?;
    let access = AdminAccess::for_user(Some(&user)).await?;
    let may_configure = AdminPath::parse(SETTINGS_PATH).is_ok_and(|path| access.may_view(&path));
    let shown: Vec<TokenView> = tokens::visible_to(&user, administrator)
        .await?
        .into_iter()
        .map(TokenView::from)
        .collect();
    let tools: Vec<ToolView> = TOOLS
        .iter()
        .filter(|tool| settings.has(tool))
        .map(|tool| ToolView {
            name: tool.name,
            write: tool.level == Level::Write,
        })
        .collect();
    Ok(inertia::render(
        "mcp::Tokens",
        props! {
            "tokens" => shown,
            "administrator" => administrator,
            "open" => settings.open() && ApiState::read().await?.is_on(ALL),
            "endpoint" => laravel::url::to(ENDPOINT),
            "probe" => PROBE,
            "mayWrite" => settings.may_write(),
            "mayConfigure" => may_configure,
            "tools" => tools,
            "days" => settings.default_days(),
            "maxDays" => settings.most_days(),
        },
    ))
}

/// A token to make.
#[laravel::input]
#[validate(authenticated)]
pub struct TokenForm {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(required, one_of(["read", "write"]))]
    level: String,
    #[validate(required)]
    days: Option<i64>,
    #[serde(default)]
    #[validate(max_items(50), each(max_length(64)))]
    tools: Vec<String>,
}

/// Makes a token for the administrator and shows it once.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
pub async fn create(
    Authenticated(user): Authenticated<AdminUser>,
    input: ValidRequest<TokenForm>,
) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    let settings = McpSettings::read().await?;
    let mut errors = InvalidInput::new();
    let name: String = form
        .name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_MAX)
        .collect();
    if name.is_empty() {
        errors.add("name", trans("admin.mcp.name_required", &[]).await?);
    }
    let level = if form.level == "write" {
        Level::Write
    } else {
        Level::Read
    };
    if level == Level::Write && !settings.may_write() {
        errors.add("level", trans("admin.mcp.error_no_write_tool", &[]).await?);
    }
    let (days, most) = (form.days.unwrap_or(0), settings.most_days());
    if !(1..=most).contains(&days) {
        errors.add(
            "days",
            trans("admin.mcp.error_days", &[("max", &most.to_string())]).await?,
        );
    }
    let mut chosen = form.tools;
    chosen.sort();
    chosen.dedup();
    if chosen.iter().any(|tool| find(tool).is_none()) {
        errors.add("tools", trans("admin.mcp.error_tools", &[]).await?);
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    let new = NewToken {
        name,
        level,
        tools: chosen,
        days,
    };
    let client = ApiClient {
        name: None,
        ip: request.ip().to_string(),
        user_agent: request.header("user-agent").unwrap_or_default().to_owned(),
    };
    let (token, id) = tokens::issue(&user, &new, client).await?;
    tracing::info!(admin = %user.id, token = %id, "MCP token made");
    inertia::flash(NEW_TOKEN_FLASH, token)?;
    inertia::flash(STATUS_FLASH, trans("admin.mcp.msg_token_created", &[]).await?)?;
    Ok(Redirect::back())
}

/// Ends a token.
///
/// # Errors
///
/// `404` when there is none the administrator may see; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
pub async fn revoke(
    Authenticated(user): Authenticated<AdminUser>,
    auth: Auth<AdminUser>,
    Params(id): Params<String>,
) -> laravel::Result<Redirect> {
    let administrator = signed_in_administrator(&auth).await?;
    laravel::abort_unless(tokens::revoke(&user, administrator, &id).await?, 404)?;
    inertia::flash(STATUS_FLASH, trans("admin.mcp.msg_token_revoked", &[]).await?)?;
    Ok(Redirect::back())
}

/// The settings of the site.
///
/// # Errors
///
/// Configuration or translation failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-package-install
pub async fn settings(store: AdminStore) -> laravel::Result<Page> {
    let labels = translator().await?;
    let form = view(&settings::form(), &store).await?;
    let no_tabs: [(); 0] = [];
    Ok(inertia::render(
        "core::config/Form",
        props! {
            "form" => form,
            "tabs" => no_tabs,
            "active" => FORM,
            "secretLabels" => props! {},
            "globalHint" => labels.get("admin.config.global_hint", &[]),
        },
    ))
}

/// Submitted values of the settings.
#[laravel::input]
#[validate(authenticated)]
pub struct SettingsForm {
    // WHY: a cleared field arrives blank, which the framework reads as null; `Option` lets it through as "empty".
    #[serde(default)]
    #[validate(max_items(60), each(max_length(1000)))]
    values: BTreeMap<String, Option<String>>,
}

/// Saves the settings of the site.
///
/// # Errors
///
/// Field errors on `values.<key>`; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-package-install
pub async fn save_settings(store: AdminStore, Valid(form): Valid<SettingsForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let values: BTreeMap<String, String> = form
        .values
        .into_iter()
        .map(|(key, value)| (key, value.unwrap_or_default()))
        .collect();
    if let Err(problems) = save(&settings::form(), &store, &values, &[]).await? {
        let mut errors = InvalidInput::new();
        for problem in problems {
            errors.add(format!("values.{}", problem.key), rule_message(problem.rule, &labels));
        }
        return Err(errors.into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.setting_saved", &[]))?;
    Ok(Redirect::back())
}
