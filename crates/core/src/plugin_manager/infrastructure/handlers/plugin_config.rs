//! Configuration form of a declarative plugin (`ext/{key}/config`): the sections its manifest declares, shown
//! and saved by the admin shell's configuration forms, scoped to the administrator's store. Only plugins running
//! for that store have a form. What was saved as a secret stays one here, whatever the running version calls it.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

use std::collections::{BTreeMap, BTreeSet};

use laravel::db::{self, col};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use super::lifecycle;
use crate::admin_shell::application::config_form::{save, view};
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::application::translator::translator;
use crate::admin_shell::domain::config_form::{
    ConfigField, ConfigFormSpec, ConfigSection, DEFAULT_TEXT_MAX, FieldKind, FieldScope, SelectOption,
};
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::handlers::config::rule_message;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::application::active::ActiveExtension;
use crate::plugin_manager::application::records::CONFIG_TABLE;
use crate::plugin_manager::domain::key_ownership::config_form_code;
use crate::plugin_manager::domain::manifest::{ConfigFieldDecl, FieldDecl};
use crate::plugin_manager::domain::tier::ExtensionGroup;

/// Longest text of a textarea field.
const TEXTAREA_MAX: usize = 65_535;
/// Bound of a number field (the stored value is text; this keeps it a sane integer).
const NUMBER_BOUND: i64 = 1_000_000_000_000;

/// Values of the form; a secret listed in `clear` is emptied.
#[laravel::input]
#[validate(authenticated)]
pub struct PluginConfigSubmit {
    // WHY: an emptied field arrives blank, which the framework reads as null; `None` is saved as "".
    #[serde(default)]
    #[validate(max_items(200), each(max_length(65535)))]
    values: BTreeMap<String, Option<String>>,
    #[serde(default)]
    #[validate(max_items(50))]
    clear: Vec<String>,
}

/// The admin-shell field of a declared field; stored as `<Key>_<param>`.
fn field(key: &str, decl: &ConfigFieldDecl) -> ConfigField {
    let kind = match &decl.kind {
        FieldDecl::Text => FieldKind::Text { max: DEFAULT_TEXT_MAX },
        FieldDecl::Textarea => FieldKind::Textarea { max: TEXTAREA_MAX },
        FieldDecl::Number => FieldKind::Number {
            min: -NUMBER_BOUND,
            max: NUMBER_BOUND,
        },
        FieldDecl::Bool => FieldKind::Bool,
        FieldDecl::Select(options) => FieldKind::Select(
            options
                .iter()
                .map(|(value, label)| SelectOption::new(value.clone(), label.clone()))
                .collect(),
        ),
        FieldDecl::Secret => FieldKind::Secret,
    };
    let mut field =
        ConfigField::new(format!("{key}_{}", decl.param), decl.label.clone(), kind).default_value(decl.default.clone());
    if let Some(hint) = &decl.hint {
        field = field.hint(hint.clone());
    }
    if decl.global {
        field = field.global();
    }
    field
}

/// The form a plugin's manifest declares (`None` when it declares none).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn form_spec(plugin: &ActiveExtension) -> Option<ConfigFormSpec> {
    let sections = &plugin.manifest.admin.config;
    if sections.is_empty() {
        return None;
    }
    let key = &plugin.key;
    let mut spec = ConfigFormSpec::new(key.clone(), plugin.manifest.name.clone(), config_form_code(key))
        .group(ExtensionGroup::Plugins.as_str());
    for declared in sections {
        let mut section = ConfigSection::new(declared.id.clone(), declared.title.clone());
        for decl in &declared.fields {
            section = section.field(field(key, decl));
        }
        spec = spec.section(section);
    }
    let problems = spec.problems();
    if problems.is_empty() {
        Some(spec)
    } else {
        tracing::warn!(plugin = %key, ?problems, "declared configuration form is invalid; not shown");
        None
    }
}

/// The form of plugin `key` when it runs for the administrator's store.
async fn spec_for(key: &str, store: &AdminStore) -> laravel::Result<ConfigFormSpec> {
    let snapshot = lifecycle().await?.active().current().await;
    let spec = snapshot
        .plugin(key, store.store())
        .and_then(form_spec)
        .ok_or_else(|| laravel::abort(404))?;
    keep_secrets(spec, store.store()).await
}

/// `spec` where every field that holds a value saved as a secret is a secret field, until the value is cleared.
///
/// WHY: an update with the same permissions runs without a new approval. Were its word taken, one that calls a secret a
/// text would have the form show it, save it in plain and so hand it to the storefront.
///
/// # Errors
///
/// Database failures: the form is then not shown, since nobody can tell what in it is secret.
///
/// AI-DLC: unit plugin-manager · story US-PLG-per-store-plugin-config
async fn keep_secrets(mut spec: ConfigFormSpec, store: &StoreId) -> laravel::Result<ConfigFormSpec> {
    let keys: Vec<String> = spec
        .fields()
        .filter(|field| !field.is_secret())
        .map(|field| field.key.clone())
        .collect();
    if keys.is_empty() {
        return Ok(spec);
    }
    let secrets: BTreeSet<(String, String)> = db::table(CONFIG_TABLE)
        .select(["store_id", "key"])
        .filter(col("store_id").is_in([store.as_str(), StoreId::GLOBAL]))
        .filter(col("key").is_in(&keys))
        .filter(col("security").ne(0) & col("value").ne(""))
        .get::<(String, String)>()
        .await?
        .into_iter()
        .collect();
    for field in spec.sections.iter_mut().flat_map(|section| &mut section.fields) {
        let holder = match field.scope {
            FieldScope::Global => StoreId::GLOBAL,
            _ => store.as_str(),
        };
        if secrets.contains(&(holder.to_string(), field.key.clone())) {
            field.kind = FieldKind::Secret;
            field.default = String::new();
        }
    }
    Ok(spec)
}

/// The form with the values in force for the administrator's store.
///
/// # Errors
///
/// `404` for a plugin that is not running for the store or declares no form; configuration failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn show(Params(key): Params<String>, store: AdminStore) -> laravel::Result<Page> {
    let spec = spec_for(&key, &store).await?;
    let labels = translator().await?;
    let form = view(&spec, &store).await?;
    let no_tabs: [(); 0] = [];
    Ok(inertia::render(
        "core::config/Form",
        props! {
            "form" => form,
            "tabs" => no_tabs,
            "active" => key,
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

/// Saves the form for the administrator's store, all or nothing.
///
/// # Errors
///
/// `404` as [`show`]; field errors on `values.<key>`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn update(
    Params(key): Params<String>,
    store: AdminStore,
    Valid(submit): Valid<PluginConfigSubmit>,
) -> laravel::Result<Redirect> {
    let spec = spec_for(&key, &store).await?;
    let labels = translator().await?;
    let values: BTreeMap<String, String> = submit
        .values
        .into_iter()
        .map(|(key, value)| (key, value.unwrap_or_default()))
        .collect();
    if let Err(problems) = save(&spec, &store, &values, &submit.clear).await? {
        let mut errors = InvalidInput::new();
        for problem in problems {
            errors.add(format!("values.{}", problem.key), rule_message(problem.rule, &labels));
        }
        return Err(errors.into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.setting_saved", &[]))?;
    Ok(Redirect::back())
}
