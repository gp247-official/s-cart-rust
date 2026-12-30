//! The marketplace screen: the catalog (loaded after the page opened, so a slow marketplace holds nothing back),
//! the connection of the site, and the install and update of an extension. Administrators only, by route rule and
//! again here.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005
// @aidlc-story US-PLG-online-catalog-all-cores
// @aidlc-story US-PLG-config-code-filter
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{admin_url, administrator, lifecycle, refusal};
use crate::admin_shell::application::translator::translator;
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::plugin_manager::application::lifecycle::StagedStatus;
use crate::plugin_manager::application::marketplace::connection::{connect, connection_view, disconnect};
use crate::plugin_manager::application::online_catalog::{BrowseFilters, SORTS, browse};
use crate::plugin_manager::application::online_install::{OnlineIntent, OnlineOutcome, install_online};
use crate::plugin_manager::domain::config_group::{CONFIG_GROUPS, group_label};
use crate::plugin_manager::domain::errors::ProblemCode;
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::plugin_manager::domain::version::BUILD_VERSION;

/// Longest search text sent to the marketplace, in characters.
const MAX_KEYWORD: usize = 80;

/// Filters of the screen.
#[laravel::query]
pub struct OnlineQuery {
    r#type: Option<String>,
    keyword: Option<String>,
    free: Option<String>,
    compat: Option<String>,
    sort: Option<String>,
    /// Configuration groups, comma separated.
    groups: Option<String>,
    page: Option<u32>,
}

/// The license typed for a paid extension.
#[laravel::input]
#[validate(authenticated)]
pub struct OnlineForm {
    #[serde(default)]
    #[validate(max_length(200))]
    license: Option<String>,
}

impl OnlineQuery {
    /// The filters to browse with; what is not known is dropped here.
    fn filters(&self) -> BrowseFilters {
        let wanted: Vec<&str> = self.groups.as_deref().unwrap_or_default().split(',').collect();
        let sort = self.sort.as_deref().unwrap_or_default();
        BrowseFilters {
            keyword: self
                .keyword
                .as_deref()
                .unwrap_or_default()
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_KEYWORD)
                .collect(),
            free_only: self.free.as_deref() == Some("1"),
            compatible_only: self.compat.as_deref() == Some("compatible"),
            sort: SORTS
                .iter()
                .find(|known| **known == sort)
                .unwrap_or(&SORTS[0])
                .to_string(),
            groups: CONFIG_GROUPS
                .iter()
                .filter(|group| wanted.contains(group))
                .map(|group| (*group).to_string())
                .collect(),
            page: self.page.unwrap_or(1).max(1),
        }
    }
}

/// The marketplace screen for plugins (default) or templates.
///
/// # Errors
///
/// Database, configuration or translation failures (never the marketplace's).
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
pub async fn index(Query(params): Query<OnlineQuery>) -> laravel::Result<Page> {
    let group = params
        .r#type
        .as_deref()
        .and_then(ExtensionGroup::from_slug)
        .unwrap_or(ExtensionGroup::Plugins);
    let filters = params.filters();
    let groups: Vec<Value> = if group == ExtensionGroup::Plugins {
        CONFIG_GROUPS
            .iter()
            .map(|key| json!({ "key": key, "label": group_label(key) }))
            .collect()
    } else {
        Vec::new()
    };
    let shown = json!({
        "keyword": filters.keyword, "free": filters.free_only, "sort": filters.sort, "groups": filters.groups,
        "compat": if filters.compatible_only { "compatible" } else { "all" },
    });
    Ok(inertia::render(
        "core::extension/Online",
        props! {
            "type" => group.slug(),
            "filters" => shown,
            "sorts" => SORTS,
            "groups" => groups,
            "core" => BUILD_VERSION,
            "connection" => connection_view().await?,
            "catalog" => inertia::defer(async move || catalog_prop(group, filters).await),
        },
    ))
}

/// The catalog of the screen, or the code of what went wrong with the marketplace.
async fn catalog_prop(group: ExtensionGroup, filters: BrowseFilters) -> laravel::Result<Value> {
    let service = lifecycle().await?;
    Ok(match browse(&service, group, &filters).await? {
        Ok(view) => serde_json::to_value(view)?,
        Err(error) => json!({ "error": error.code() }),
    })
}

/// Connects this site to the marketplace, or forgets the connection.
///
/// # Errors
///
/// `404` for another action; refusals on `connection`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-CLI-register-license
pub async fn connection(
    Authenticated(user): Authenticated<AdminUser>,
    Params(action): Params<String>,
) -> laravel::Result<Redirect> {
    let actor = administrator(&user).await?;
    let labels = translator().await?;
    let (result, message) = match action.as_str() {
        "connect" => (connect(&actor).await, "plugin.online.connected"),
        "disconnect" => (disconnect(&actor).await, "plugin.online.disconnected"),
        _ => return Err(laravel::abort(404)),
    };
    result.map_err(|error| refusal(error, "connection", &labels))?;
    inertia::flash(STATUS_FLASH, labels.get(message, &[]))?;
    Ok(Redirect::to(admin_url("extension/online")))
}

/// Installs or updates `(type, key)` from the marketplace. A version asking for permissions leads to their review.
///
/// # Errors
///
/// `404` for an unknown type or action; refusals on `license` (the license) or `online` (anything else), with
/// nothing changed; database or file system failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
pub async fn install(
    Authenticated(user): Authenticated<AdminUser>,
    Params((kind, key, action)): Params<(String, String, String)>,
    Valid(form): Valid<OnlineForm>,
) -> laravel::Result<Redirect> {
    let group = ExtensionGroup::from_slug(&kind).ok_or_else(|| laravel::abort(404))?;
    let (intent, back) = match action.as_str() {
        "install" => (OnlineIntent::Install, format!("extension/online?type={}", group.slug())),
        "update" => (OnlineIntent::Update, "extension".to_string()),
        _ => return Err(laravel::abort(404)),
    };
    let actor = administrator(&user).await?;
    let labels = translator().await?;
    let service = lifecycle().await?;
    let outcome = install_online(&service, (group, &key), form.license.as_deref(), intent, &actor)
        .await
        .map_err(|error| {
            let about_license = matches!(
                error.code(),
                Some(ProblemCode::LicenseRequired | ProblemCode::LicenseRefused)
            );
            refusal(error, if about_license { "license" } else { "online" }, &labels)
        })?;
    let review = admin_url(&format!("extension/{}/{key}/review", group.slug()));
    let (message, version, to) = match outcome {
        OnlineOutcome::Staged(staged) if staged.status == StagedStatus::Activated => {
            ("plugin.manager.uploaded_active", staged.version, admin_url(&back))
        }
        OnlineOutcome::Staged(staged) => ("plugin.manager.uploaded_pending", staged.version, review),
        OnlineOutcome::AlreadyPending { version } => ("plugin.manager.uploaded_pending", version, review),
        OnlineOutcome::UpToDate { version } => ("plugin.online.up_to_date", version, admin_url(&back)),
    };
    let params = [("key", key.as_str()), ("version", version.as_str())];
    inertia::flash(STATUS_FLASH, labels.get(message, &params))?;
    Ok(Redirect::to(to))
}
