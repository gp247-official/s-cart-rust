//! Templates of the store (US-FADM-005, US-FADM-template-customize-entry; ADR-front-admin-store-template-selection,
//! ADR-front-admin-theme-options-storage): the installed templates with what each lets the owner customize, the
//! choice of the store's template, and the settings page built from the options its manifest declares.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-005
// @aidlc-story US-FADM-template-customize-entry
// @aidlc-adr ADR-front-admin-store-template-selection
// @aidlc-adr ADR-front-admin-theme-options-storage

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::translator::translator;
use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use laravel::db::{self, col};
use serde::Serialize;

use crate::front_admin::domain::problems::{Checked, FieldRule, Problems};
use crate::front_admin::domain::theme_options::{OPTION_GROUP, ValueKind, checked_value, storage_key};
use crate::frontend_template_dev::ThemeEngine;
use crate::frontend_template_dev::application::asset_marks::marked;
use crate::frontend_template_dev::application::theme_engine::InstalledPackage;
use crate::frontend_template_dev::domain::manifest::{OptionKind, TemplateManifest, ThemeOption};

/// Longest configuration key and code (`gp247_admin_config.key` / `code`).
const CONFIG_KEY_MAX: usize = 50;

/// What a template lets the store owner change.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Declares options.
    Settings,
    /// Declares none (or its manifest cannot be read).
    None,
    /// Is installed but switched off, so no store can use it.
    Disabled,
}

/// A template card of the theme screen.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeCard {
    /// Template key.
    pub key: String,
    /// Display name.
    pub name: String,
    /// Installed version.
    pub version: String,
    /// Preview image URL, when the package ships it.
    pub image: Option<String>,
    /// The store renders with it.
    pub in_use: bool,
    /// What it lets the owner change.
    pub capability: Capability,
}

/// An option of the settings page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptionField {
    /// Option key.
    pub key: String,
    /// `text`, `color`, `select`, `boolean`, `number`.
    pub kind: &'static str,
    /// Label in the administrator's language (the option key when it has none).
    pub label: String,
    /// Choices of a select.
    pub choices: Vec<String>,
    /// Template default, as text.
    pub default: String,
    /// Saved value, as text (`""` = default).
    pub value: String,
}

/// The settings page of the store's template.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThemeSettings {
    /// Template key.
    pub key: String,
    /// Display name.
    pub name: String,
    /// Installed version.
    pub version: String,
    /// Options.
    pub options: Vec<OptionField>,
}

/// The manifest of an installed package (`None` when it cannot be read; logged).
fn manifest_of(package: &InstalledPackage) -> Option<TemplateManifest> {
    let bytes = std::fs::read(package.root.join("gp247.json"))
        .map_err(|error| tracing::warn!(%error, key = %package.key, "template manifest unreadable"))
        .ok()?;
    TemplateManifest::parse(&bytes)
        .map_err(|error| tracing::warn!(%error, key = %package.key, "template manifest invalid"))
        .ok()
}

/// Options of `manifest`.
fn options_of(manifest: &TemplateManifest) -> &[ThemeOption] {
    manifest.jinja.as_ref().map_or(&[], |jinja| jinja.options.as_slice())
}

/// Preview URL of the package image, when it is a public file of the package.
fn image_url(package: &InstalledPackage, manifest: &TemplateManifest) -> Option<String> {
    let image = manifest.image.as_deref()?.trim_start_matches('/');
    let image = image.strip_prefix("public/").unwrap_or(image);
    package.asset_file(image).map(|file| {
        marked(
            &format!("/theme-assets/{}/{}/{image}", package.key, package.version),
            &file,
        )
    })
}

/// Key of the template `store` renders with (`None`: base screens only).
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
pub async fn current_template(store: &StoreId) -> laravel::Result<Option<String>> {
    let engine = laravel::resolve::<ThemeEngine>().await?;
    Ok(engine.package_of(store).await?.map(|package| package.key))
}

/// The installed templates (one card per key, highest installed version): the store's template first, the ones that are
/// switched off last.
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
pub async fn cards(store: &StoreId) -> laravel::Result<Vec<ThemeCard>> {
    let engine = laravel::resolve::<ThemeEngine>().await?;
    let current = current_template(store).await?;
    let index = engine.installed().await;
    let mut cards: Vec<ThemeCard> = index
        .keys()
        .filter_map(|key| index.get(key))
        .map(|package| {
            let manifest = manifest_of(package);
            let has_options = manifest
                .as_ref()
                .is_some_and(|manifest| !options_of(manifest).is_empty());
            ThemeCard {
                key: package.key.clone(),
                name: manifest
                    .as_ref()
                    .map_or_else(|| package.key.clone(), |manifest| manifest.name.clone()),
                version: package.version.to_string(),
                image: manifest.as_ref().and_then(|manifest| image_url(package, manifest)),
                in_use: current.as_deref() == Some(package.key.as_str()),
                capability: if has_options {
                    Capability::Settings
                } else {
                    Capability::None
                },
            }
        })
        .collect();
    let off = engine.switched_off().await;
    cards.extend(off.keys().filter_map(|key| off.get(key)).map(|package| ThemeCard {
        key: package.key.clone(),
        name: manifest_of(package).map_or_else(|| package.key.clone(), |manifest| manifest.name),
        version: package.version.to_string(),
        // WHY none: the files of a template that is switched off are not served.
        image: None,
        in_use: false,
        capability: Capability::Disabled,
    }));
    cards.sort_by(|a, b| {
        let last = |card: &ThemeCard| card.capability == Capability::Disabled;
        b.in_use
            .cmp(&a.in_use)
            .then_with(|| last(a).cmp(&last(b)))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(cards)
}

/// The installed templates as choices: key and display name, by name.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit front-admin · story US-UI-009
pub async fn installed() -> laravel::Result<Vec<(String, String)>> {
    let engine = laravel::resolve::<ThemeEngine>().await?;
    let index = engine.installed().await;
    let mut names: Vec<(String, String)> = index
        .keys()
        .filter_map(|key| index.get(key))
        .map(|package| {
            let name = manifest_of(package).map_or_else(|| package.key.clone(), |manifest| manifest.name);
            (package.key.clone(), name)
        })
        .collect();
    names.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(names)
}

/// Whether a store may use template `key`, installed and switched on: the one rule of the theme screen and of the website
/// information screen.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit front-admin · story US-FADM-005
pub async fn may_use(key: &str) -> laravel::Result<bool> {
    let engine = laravel::resolve::<ThemeEngine>().await?;
    Ok(engine.installed().await.get(key).is_some())
}

/// Makes `key` the template of `store`.
///
/// # Errors
///
/// Outer: database or container failures. Inner: [`FieldRule::NotAllowed`] when `key` is not installed or switched off.
///
/// AI-DLC: unit front-admin · story US-FADM-005
pub async fn use_for_store(store: &StoreId, key: &str) -> laravel::Result<Result<(), FieldRule>> {
    if !may_use(key).await? {
        return Ok(Err(FieldRule::NotAllowed));
    }
    let updated = db::table("gp247_admin_store")
        .filter(col("id").eq(store.as_str().to_string()))
        .update(db::values! { template: key, updated_at: laravel::now() })
        .await?;
    Ok(if updated == 0 {
        Err(FieldRule::OtherStore)
    } else {
        Ok(())
    })
}

/// Name of an option kind.
fn kind_name(kind: OptionKind) -> (&'static str, ValueKind) {
    match kind {
        OptionKind::Text => ("text", ValueKind::Text),
        OptionKind::Color => ("color", ValueKind::Color),
        OptionKind::Select => ("select", ValueKind::Select),
        OptionKind::Boolean => ("boolean", ValueKind::Boolean),
        OptionKind::Number => ("number", ValueKind::Number),
    }
}

/// A manifest default as the form shows it.
fn default_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Bool(on) => if *on { "1" } else { "0" }.to_string(),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The settings page of `key`, when it is the template `store` renders with and it declares options.
///
/// # Errors
///
/// Database, configuration or container failures.
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
pub async fn settings(store: &StoreId, key: &str) -> laravel::Result<Option<ThemeSettings>> {
    if current_template(store).await?.as_deref() != Some(key) {
        return Ok(None);
    }
    let engine = laravel::resolve::<ThemeEngine>().await?;
    let index = engine.installed().await;
    let Some(package) = index.get(key) else {
        return Ok(None);
    };
    let Some(manifest) = manifest_of(package) else {
        return Ok(None);
    };
    if options_of(&manifest).is_empty() {
        return Ok(None);
    }
    let values = laravel::resolve::<CoreConfigRepository>().await?.values(store).await?;
    // WHY here: the browser only knows the labels of the admin, not those of the storefront a template names.
    let labels = translator().await?;
    let options = options_of(&manifest)
        .iter()
        .map(|option| OptionField {
            key: option.key.clone(),
            kind: kind_name(option.kind).0,
            label: option
                .label
                .as_deref()
                .map_or_else(|| option.key.clone(), |label| labels.get(label, &[])),
            choices: option.choices.clone().unwrap_or_default(),
            default: default_text(&option.default),
            value: values.get(&storage_key(key, &option.key)).cloned().unwrap_or_default(),
        })
        .collect();
    Ok(Some(ThemeSettings {
        key: key.to_string(),
        name: manifest.name.clone(),
        version: package.version.to_string(),
        options,
    }))
}

/// Saves the option values `posted` (option key → typed value) of the store's template `key`; an empty value
/// removes the saved one; keys the manifest does not declare are ignored.
///
/// # Errors
///
/// Outer: database, configuration or container failures; `Ok(None)` when `key` is not the store's template with
/// options. Inner: every refused option, on field `options.<key>` (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
pub async fn save(
    store: &StoreId,
    key: &str,
    posted: &BTreeMap<String, Option<String>>,
) -> laravel::Result<Option<Checked<()>>> {
    let Some(page) = settings(store, key).await? else {
        return Ok(None);
    };
    let mut problems = Problems::new();
    let mut writes: Vec<(String, Option<String>)> = Vec::new();
    for option in &page.options {
        let field = format!("options.{}", option.key);
        let storage = storage_key(key, &option.key);
        if storage.len() > CONFIG_KEY_MAX || key.len() > CONFIG_KEY_MAX {
            problems.add(field, FieldRule::TooLong { max: CONFIG_KEY_MAX });
            continue;
        }
        let kind = match option.kind {
            "color" => ValueKind::Color,
            "select" => ValueKind::Select,
            "boolean" => ValueKind::Boolean,
            "number" => ValueKind::Number,
            _ => ValueKind::Text,
        };
        let raw = posted.get(&option.key).and_then(Option::as_deref).unwrap_or("");
        if let Some(value) = problems.take(field, checked_value(kind, &option.choices, raw)) {
            writes.push((storage, value));
        }
    }
    if !problems.is_empty() {
        return Ok(Some(Err(problems.into_vec())));
    }
    let store_id = store.as_str().to_string();
    db::transaction(async |_| {
        for (storage, value) in &writes {
            match value {
                Some(value) => {
                    db::query!(
                        r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort, created_at, updated_at)
                           VALUES ({OPTION_GROUP}, {key}, {storage}, {value}, 0, {store_id}, 0, now(), now())
                           ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value, updated_at = now()
                           WHERE gp247_admin_config."group" = {OPTION_GROUP}"#
                    )
                    .update()
                    .await?;
                }
                None => {
                    db::table("gp247_admin_config")
                        .filter(col("key").eq(storage.clone()) & col("store_id").eq(store_id.clone()))
                        .delete()
                        .await?;
                }
            }
        }
        Ok(())
    })
    .await?;
    laravel::resolve::<CoreConfigRepository>()
        .await?
        .invalidate(store)
        .await?;
    Ok(Some(Ok(())))
}
