//! Shop settings tab of the configuration hub (`shop::config/ShopConfig`, path `shop_config` as in S-Cart PHP):
//! seven sub-tabs, each a declarative form saved for the scope of its keys (ADR-shop-admin-shop-config-hub-tabs).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-shop-config-into-hub
// @aidlc-story US-SADM-shop-config-scope-levels
// @aidlc-adr ADR-shop-admin-shop-config-hub-tabs

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::config_form::{save, view};
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::handlers::config::{rule_message, visible_tabs};
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::plugin_manager::infrastructure::handlers::admin_url;
use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::shop_admin::application::settings::effective;
use crate::shop_admin::application::shop_config::{HUB_TAB, SHOP_CONFIG_PATH, choices, spec};
use crate::shop_admin::domain::shop_settings::SettingsTab;

/// Sub-tab asked for.
#[laravel::query]
pub struct ShopConfigQuery {
    tab: Option<String>,
}

/// Posted values of a sub-tab.
#[laravel::input]
#[validate(authenticated)]
pub struct ShopConfigSubmit {
    // WHY: a cleared field arrives blank, which the framework reads as null; `Option` lets it through as "empty".
    #[serde(default)]
    #[validate(max_items(60), each(max_length(2000)))]
    values: BTreeMap<String, Option<String>>,
}

/// A sub-tab link.
#[derive(Debug, Serialize)]
struct SubTab {
    key: &'static str,
    label: String,
    url: String,
}

/// The sub-tab `key` names when this administrator may see it, else the first one they see.
fn resolve_tab(key: Option<&str>, root: bool) -> SettingsTab {
    let visible = SettingsTab::visible(root);
    key.and_then(SettingsTab::parse)
        .filter(|tab| visible.contains(tab))
        .or_else(|| visible.first().copied())
        .unwrap_or(SettingsTab::Customer)
}

/// The tab: the form of the chosen sub-tab with the values in force for the administrator's store.
///
/// # Errors
///
/// Database, container or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-shop-config-into-hub
pub async fn show(
    Query(query): Query<ShopConfigQuery>,
    store: AdminStore,
    auth: Auth<AdminUser>,
) -> laravel::Result<Page> {
    let labels = translator().await?;
    let tab = resolve_tab(query.tab.as_deref(), store.is_root());
    let base = admin_url(SHOP_CONFIG_PATH);
    let sub_tabs: Vec<SubTab> = SettingsTab::visible(store.is_root())
        .into_iter()
        .map(|item| SubTab {
            key: item.key(),
            label: labels.get(item.label(), &[]),
            url: format!("{base}?tab={}", item.key()),
        })
        .collect();
    let form = view(&spec(tab, &choices(tab).await?), &store).await?;
    let mail_on = effective(store.store())
        .await?
        .get("email_action_mode")
        .is_none_or(|value| value == "1");
    Ok(inertia::render(
        "shop::config/ShopConfig",
        props! {
            "form" => form,
            "tabs" => visible_tabs(&auth, &labels).await?,
            "active" => HUB_TAB,
            "subTabs" => sub_tabs,
            "activeSub" => tab.key(),
            "saveUrl" => format!("{base}/{}", tab.key()),
            "rootStore" => store.is_root(),
            "mailOn" => mail_on,
            "addressMappingUrl" => admin_url("address_mapping"),
        },
    ))
}

/// Saves sub-tab `tab` for the administrator's store: shared catalog settings from the root store only, customer
/// and order settings as the GLOBAL base (root) or the store's override, the rest in the store's own rows.
///
/// # Errors
///
/// `404` for an unknown sub-tab or one this administrator does not see; field errors on `values.<key>`; database
/// failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-shop-config-scope-levels
pub async fn update(
    Params(tab): Params<String>,
    store: AdminStore,
    Valid(submit): Valid<ShopConfigSubmit>,
) -> laravel::Result<Redirect> {
    let Some(tab) = SettingsTab::parse(&tab).filter(|tab| SettingsTab::visible(store.is_root()).contains(tab)) else {
        return Err(laravel::abort(404));
    };
    let labels = translator().await?;
    let values: BTreeMap<String, String> = submit
        .values
        .into_iter()
        .map(|(key, value)| (key, value.unwrap_or_default()))
        .collect();
    if let Err(problems) = save(&spec(tab, &choices(tab).await?), &store, &values, &[]).await? {
        let mut errors = InvalidInput::new();
        for problem in problems {
            errors.add(format!("values.{}", problem.key), rule_message(problem.rule, &labels));
        }
        return Err(errors.into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.setting_saved", &[]))?;
    Ok(Redirect::to(format!(
        "{}?tab={}",
        admin_url(SHOP_CONFIG_PATH),
        tab.key()
    )))
}
