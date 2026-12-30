//! What a storefront part of a declarative plugin knows of its own plugin: the settings its manifest declares, with the
//! values of the page's store, and the files in its `public/`. Secret settings are left out here, in the server, so a
//! part — which may render in another process — cannot even tell whether one is set; what was once saved as a secret
//! stays out even when a later manifest calls it text.
// @aidlc-unit frontend-template-dev
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-PLG-per-store-plugin-config
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

use std::collections::BTreeMap;
use std::path::PathBuf;

use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::active::{ActiveExtension, ActiveSnapshot, PluginPartial};
use gp247_core::plugin_manager::application::records::CONFIG_TABLE;
use gp247_core::plugin_manager::domain::manifest::{ConfigFieldDecl, FieldDecl};
use laravel::db::{self, col};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::theme_engine::public_file;

/// Name of the variable a part reads its own plugin from; only parts of declarative plugins have it.
pub const PLUGIN_VARIABLE: &str = "plugin";

/// A declarative plugin as its own parts see it.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginPackage {
    /// Plugin key.
    pub key: String,
    /// Running version.
    pub version: String,
    /// Directory of this version.
    root: PathBuf,
    /// Settings by parameter name, without the secret ones.
    config: BTreeMap<String, Value>,
}

impl PluginPackage {
    /// `plugin` with the settings `stored` gives (a declared field to its stored value, `None` while nothing is saved).
    pub fn new(plugin: &ActiveExtension, stored: impl Fn(&ConfigFieldDecl) -> Option<String>) -> Self {
        let fields = plugin
            .manifest
            .admin
            .config
            .iter()
            .flat_map(|section| &section.fields)
            .filter(|field| field.kind != FieldDecl::Secret);
        Self {
            key: plugin.key.clone(),
            version: plugin.version.as_str().to_string(),
            root: plugin.path.clone(),
            config: fields
                .map(|field| (field.param.clone(), setting(field, stored(field).as_deref())))
                .collect(),
        }
    }

    /// The file of asset `path` under `public/`, when the plugin ships it.
    pub fn asset_file(&self, path: &str) -> Option<PathBuf> {
        public_file(&self.root, path)
    }

    /// The variable the parts read. Its texts are escaped when printed, whatever the setting is called: an administrator
    /// typed them, nothing sanitized them.
    pub fn variable(&self) -> minijinja::Value {
        minijinja::Value::from_serialize(serde_json::json!({
            "key": self.key,
            "version": self.version,
            "config": self.config,
        }))
    }
}

/// Value of `field`: the stored text read as the declared kind, else the default of the manifest.
fn setting(field: &ConfigFieldDecl, stored: Option<&str>) -> Value {
    // WHY the default again: an update may change the kind of a setting, and the old text then no longer fits.
    stored
        .and_then(|text| typed(&field.kind, text))
        .or_else(|| typed(&field.kind, &field.default))
        .unwrap_or(Value::Null)
}

/// `text` as a value of `kind`; `None` when it does not fit. An empty number is no value, an empty switch is off.
fn typed(kind: &FieldDecl, text: &str) -> Option<Value> {
    match kind {
        FieldDecl::Text | FieldDecl::Textarea => Some(Value::from(text)),
        FieldDecl::Number if text.is_empty() => Some(Value::Null),
        FieldDecl::Number => text.parse::<i64>().ok().map(Value::from),
        FieldDecl::Bool => match text {
            "1" => Some(Value::Bool(true)),
            "0" | "" => Some(Value::Bool(false)),
            _ => None,
        },
        FieldDecl::Select(options) => {
            let known = text.is_empty() || options.iter().any(|(value, _)| value == text);
            known.then(|| Value::from(text))
        }
        FieldDecl::Secret => None,
    }
}

/// The plugins behind `partials`, by key, with the settings in force for `store`. Settings that cannot be read are
/// logged and show their defaults: a broken configuration must not take the page down.
///
/// AI-DLC: unit plugin-manager · story US-PLG-per-store-plugin-config
pub async fn plugin_packages(
    partials: &[PluginPartial],
    snapshot: &ActiveSnapshot,
    store: &StoreId,
) -> BTreeMap<String, PluginPackage> {
    let plugins: BTreeMap<&str, &ActiveExtension> = partials
        .iter()
        .filter_map(|partial| snapshot.plugin(&partial.key, store))
        .map(|plugin| (plugin.key.as_str(), plugin))
        .collect();
    let rows: Vec<String> = plugins
        .values()
        .flat_map(|plugin| {
            plugin
                .manifest
                .admin
                .config
                .iter()
                .map(move |section| (plugin, section))
        })
        .flat_map(|(plugin, section)| section.fields.iter().map(|field| row_key(plugin, field)))
        .collect();
    let settings = Settings::load(store, &rows).await.unwrap_or_else(|error| {
        tracing::warn!(%error, "plugin settings unavailable; using the defaults");
        Settings::default()
    });
    plugins
        .into_values()
        .map(|plugin| {
            let package = PluginPackage::new(plugin, |field| settings.get(&row_key(plugin, field), field.global));
            (plugin.key.clone(), package)
        })
        .collect()
}

/// Key of the row the settings form of `plugin` saves `field` in.
fn row_key(plugin: &ActiveExtension, field: &ConfigFieldDecl) -> String {
    format!("{}_{}", plugin.key, field.param)
}

/// Saved settings a part may see, by row key: those of the store and those of the whole site.
#[derive(Default)]
struct Settings {
    own: BTreeMap<String, String>,
    shared: BTreeMap<String, String>,
}

/// A saved setting.
#[derive(db::FromRow)]
struct SavedRow {
    store_id: String,
    key: String,
    value: Option<String>,
    security: Option<i32>,
}

impl Settings {
    /// The settings among `keys` saved for `store` or for the whole site, without those saved as a secret.
    async fn load(store: &StoreId, keys: &[String]) -> laravel::Result<Self> {
        if keys.is_empty() {
            return Ok(Self::default());
        }
        // WHY not the configuration repository: it hands secrets out decrypted and does not say which ones they are, and
        // the manifest cannot be trusted to: an update may declare as text what was typed into a secret field.
        let rows: Vec<SavedRow> = db::table(CONFIG_TABLE)
            .select(["store_id", "key", "value", "security"])
            .filter(col("store_id").is_in([store.as_str(), StoreId::GLOBAL]))
            .filter(col("key").is_in(keys))
            .get()
            .await?;
        let mut settings = Self::default();
        for row in rows {
            let value = row.value.unwrap_or_default();
            // WHY an empty one passes: an administrator cleared the secret, and the part shows nothing, as the form does.
            if row.security.unwrap_or(0) != 0 && !value.is_empty() {
                continue;
            }
            let values = if row.store_id == StoreId::GLOBAL {
                &mut settings.shared
            } else {
                &mut settings.own
            };
            values.insert(row.key, value);
        }
        Ok(settings)
    }

    /// The saved value of `key`, the one of the whole site when `global`.
    fn get(&self, key: &str, global: bool) -> Option<String> {
        let values = if global { &self.shared } else { &self.own };
        values.get(key).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn field(kind: FieldDecl, default: &str) -> ConfigFieldDecl {
        ConfigFieldDecl {
            param: "x".into(),
            label: "x".into(),
            hint: None,
            kind,
            default: default.into(),
            global: false,
        }
    }

    #[test]
    fn a_setting_has_the_type_it_was_declared_with() {
        let tone = FieldDecl::Select(vec![("calm".into(), "l".into()), ("loud".into(), "l".into())]);
        let cases = [
            (field(FieldDecl::Text, "a"), None, json!("a")),
            (field(FieldDecl::Text, "a"), Some(""), json!("")),
            (field(FieldDecl::Textarea, ""), Some("<b>"), json!("<b>")),
            (field(FieldDecl::Number, "2"), None, json!(2)),
            (field(FieldDecl::Number, "2"), Some("7"), json!(7)),
            (field(FieldDecl::Number, "2"), Some(""), json!(null)),
            (field(FieldDecl::Number, "2"), Some("many"), json!(2)),
            (field(FieldDecl::Number, ""), None, json!(null)),
            (field(FieldDecl::Bool, ""), None, json!(false)),
            (field(FieldDecl::Bool, "0"), Some("1"), json!(true)),
            (field(FieldDecl::Bool, "1"), Some("0"), json!(false)),
            (field(FieldDecl::Bool, "1"), Some("yes"), json!(true)),
            (field(tone.clone(), "calm"), Some("loud"), json!("loud")),
            (field(tone.clone(), "calm"), Some("gone"), json!("calm")),
            (field(tone, ""), None, json!("")),
        ];
        for (field, stored, expected) in cases {
            assert_eq!(setting(&field, stored), expected, "{field:?} {stored:?}");
        }
    }
}
