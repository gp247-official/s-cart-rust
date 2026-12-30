//! The declarative `admin` section of a manifest: menu items and the configuration form a P1 plugin declares.
//! Parameter names never take a name the core manages for the extension (`<Key>_installed_version`).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-plugin-manager-manifest-contract
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

use serde_json::Value;

use super::manifest::{
    AdminDecl, ConfigFieldDecl, ConfigSectionDecl, FieldDecl, MAX_ITEMS, MAX_TEXT, MenuDecl, Reader, unknown_keys,
    valid_ident, valid_label,
};
use super::tier::Tier;

/// Parameter names the core keeps for itself: `<Key>_installed_version` holds the converged data version.
pub const RESERVED_PARAMS: [&str; 1] = ["installed_version"];

/// Reads `admin` (declarative only).
pub(super) fn read_admin(reader: &mut Reader<'_>, tier: Tier) -> AdminDecl {
    let Some(value) = reader.root.get("admin").filter(|v| !v.is_null()) else {
        return AdminDecl::default();
    };
    if tier != Tier::Declarative {
        reader.invalid(format!("admin is not allowed for the {tier} tier"));
        return AdminDecl::default();
    }
    let Some(map) = value.as_object() else {
        reader.invalid("admin must be an object");
        return AdminDecl::default();
    };
    if let Some(unknown) = unknown_keys(map, &["menu", "config"]) {
        reader.invalid(format!("admin has unknown keys: {unknown}"));
        return AdminDecl::default();
    }
    let menu = match map.get("menu") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(items)) if items.len() <= MAX_ITEMS => items.iter().map(menu_item).collect(),
        Some(_) => None,
    };
    let config = match map.get("config") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(value) => config_sections(value),
    };
    match (menu, config) {
        (Some(menu), Some(config)) if unique(menu.iter().map(|m| m.key.as_str())) => AdminDecl { menu, config },
        (None, _) | (Some(_), Some(_)) => {
            reader.invalid("admin.menu items are {key, label, icon, parent, order} with unique keys");
            AdminDecl::default()
        }
        (_, None) => {
            reader.invalid("admin.config is {sections: [{id, title, fields: [...]}]} with known keys and types");
            AdminDecl::default()
        }
    }
}

/// Whether every item of `items` is distinct.
fn unique<'a>(items: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    items.into_iter().all(|item| seen.insert(item))
}

/// One menu item.
fn menu_item(item: &Value) -> Option<MenuDecl> {
    let map = item.as_object()?;
    if unknown_keys(map, &["key", "label", "icon", "parent", "order"]).is_some() {
        return None;
    }
    let text = |key: &str| map.get(key).and_then(Value::as_str);
    let label_ok = |key: &str| match map.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) if valid_label(s) => Some(Some(s.clone())),
        _ => None,
    };
    Some(MenuDecl {
        key: text("key").filter(|k| valid_ident(k))?.to_string(),
        label: text("label").filter(|l| valid_label(l))?.to_string(),
        icon: label_ok("icon")?,
        parent: match map.get("parent") {
            None | Some(Value::Null) => None,
            Some(Value::String(p)) if valid_ident(p) => Some(p.clone()),
            _ => return None,
        },
        order: match map.get("order") {
            None => 0,
            Some(n) => n.as_i64().filter(|n| (-10_000..=10_000).contains(n))?,
        },
    })
}

/// The `config` object: `{ "sections": [ { "id", "title", "fields": [...] } ] }`.
fn config_sections(value: &Value) -> Option<Vec<ConfigSectionDecl>> {
    let map = value.as_object()?;
    if unknown_keys(map, &["sections"]).is_some() {
        return None;
    }
    let sections = map
        .get("sections")?
        .as_array()
        .filter(|s| !s.is_empty() && s.len() <= MAX_ITEMS)?;
    let parsed: Vec<ConfigSectionDecl> = sections.iter().map(config_section).collect::<Option<_>>()?;
    let ids_unique = unique(parsed.iter().map(|s| s.id.as_str()));
    let params_unique = unique(parsed.iter().flat_map(|s| s.fields.iter().map(|f| f.param.as_str())));
    (ids_unique && params_unique).then_some(parsed)
}

/// One configuration section.
fn config_section(value: &Value) -> Option<ConfigSectionDecl> {
    let map = value.as_object()?;
    if unknown_keys(map, &["id", "title", "fields"]).is_some() {
        return None;
    }
    let fields = map
        .get("fields")?
        .as_array()
        .filter(|f| !f.is_empty() && f.len() <= MAX_ITEMS)?;
    Some(ConfigSectionDecl {
        id: map.get("id")?.as_str().filter(|id| valid_ident(id))?.to_string(),
        title: map.get("title")?.as_str().filter(|t| valid_label(t))?.to_string(),
        fields: fields.iter().map(config_field).collect::<Option<_>>()?,
    })
}

/// One configuration field.
fn config_field(value: &Value) -> Option<ConfigFieldDecl> {
    let map = value.as_object()?;
    if unknown_keys(map, &["key", "label", "hint", "type", "options", "default", "scope"]).is_some() {
        return None;
    }
    let kind = match map.get("type")?.as_str()? {
        "text" => FieldDecl::Text,
        "textarea" => FieldDecl::Textarea,
        "number" => FieldDecl::Number,
        "bool" => FieldDecl::Bool,
        "secret" => FieldDecl::Secret,
        "select" => FieldDecl::Select(select_options(map.get("options")?)?),
        _ => return None,
    };
    if !matches!(kind, FieldDecl::Select(_)) && map.contains_key("options") {
        return None;
    }
    let default = match map.get("default") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) if s.chars().count() <= MAX_TEXT && !matches!(kind, FieldDecl::Secret) => s.clone(),
        Some(Value::Number(n)) if matches!(kind, FieldDecl::Number) => n.as_i64()?.to_string(),
        Some(Value::Bool(b)) if matches!(kind, FieldDecl::Bool) => if *b { "1" } else { "0" }.to_string(),
        _ => return None,
    };
    let global = match map.get("scope").map(Value::as_str) {
        None => false,
        Some(Some("global")) => true,
        Some(Some("store")) => false,
        Some(_) => return None,
    };
    Some(ConfigFieldDecl {
        param: map
            .get("key")?
            .as_str()
            .filter(|k| valid_ident(k) && !RESERVED_PARAMS.contains(k))?
            .to_string(),
        label: map.get("label")?.as_str().filter(|l| valid_label(l))?.to_string(),
        hint: match map.get("hint") {
            None => None,
            Some(h) => Some(h.as_str().filter(|h| valid_label(h))?.to_string()),
        },
        kind,
        default,
        global,
    })
}

/// Options of a select field: `[{"value", "label"}]`.
fn select_options(value: &Value) -> Option<Vec<(String, String)>> {
    let items = value.as_array().filter(|o| !o.is_empty() && o.len() <= MAX_ITEMS)?;
    items
        .iter()
        .map(|item| {
            let map = item.as_object()?;
            if unknown_keys(map, &["value", "label"]).is_some() {
                return None;
            }
            let value = map.get("value")?.as_str().filter(|v| !v.is_empty() && v.len() <= 100)?;
            let label = map.get("label")?.as_str().filter(|l| valid_label(l))?;
            Some((value.to_string(), label.to_string()))
        })
        .collect()
}
