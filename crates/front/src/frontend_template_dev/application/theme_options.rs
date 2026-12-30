//! Option values a store owner saved for its template (ADR-front-admin-theme-options-storage decision 4): the
//! defaults of the manifest, each replaced by the store's saved value when that value still fits the default's
//! type (an upgrade that changes an option's type falls back to the default). Values come from the core
//! configuration repository, which keeps them in memory until a save announces a change.
// @aidlc-unit frontend-template-dev
// @aidlc-unit front-admin
// @aidlc-story US-FADM-template-customize-entry
// @aidlc-adr ADR-front-admin-theme-options-storage

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use serde_json::Value;

use super::theme_engine::InstalledPackage;
use crate::front_admin::domain::theme_options::storage_key;

/// `package` with the option values `store` saved (unchanged without a store or a package).
///
/// AI-DLC: unit front-admin · story US-FADM-template-customize-entry
pub async fn with_store_options(
    store: Option<&StoreId>,
    package: Option<InstalledPackage>,
) -> Option<InstalledPackage> {
    let mut package = package?;
    let Some(store) = store else {
        return Some(package);
    };
    let repository = match laravel::resolve::<CoreConfigRepository>().await {
        Ok(repository) => repository,
        Err(error) => {
            tracing::warn!(%error, "template options unavailable; using the defaults");
            return Some(package);
        }
    };
    let values = match repository.values(store).await {
        Ok(values) => values,
        Err(error) => {
            tracing::warn!(%error, "template options unavailable; using the defaults");
            return Some(package);
        }
    };
    for (key, value) in &mut package.options {
        if let Some(saved) = values.get(&storage_key(&package.key, key))
            && let Some(typed) = typed_like(value, saved)
        {
            *value = typed;
        }
    }
    Some(package)
}

/// `saved` read with the type of `default`: a boolean from `1` / `0`, a number, or text.
pub fn typed_like(default: &Value, saved: &str) -> Option<Value> {
    match default {
        Value::Bool(_) => match saved {
            "1" => Some(Value::Bool(true)),
            "0" => Some(Value::Bool(false)),
            _ => None,
        },
        // WHY: an integer default stays an integer (`4`, not `4.0`): templates print it in class names and CSS.
        Value::Number(number) if number.is_i64() || number.is_u64() => {
            saved.parse::<i64>().ok().map(|integer| Value::Number(integer.into()))
        }
        Value::Number(_) => saved
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        // WHY: a colour default stays a colour; templates print colours inside `<style>`, where HTML escaping does not
        // stop CSS (the admin already checks colours on save — this is the second line).
        Value::String(default) if is_hex_color(default) => {
            is_hex_color(saved).then(|| Value::String(saved.to_string()))
        }
        _ => Some(Value::String(saved.to_string())),
    }
}

/// Whether `text` is a `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` colour.
fn is_hex_color(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saved_values_take_the_type_of_the_default() {
        assert_eq!(typed_like(&json!(false), "1"), Some(json!(true)));
        assert_eq!(typed_like(&json!(true), "x"), None);
        assert_eq!(typed_like(&json!(3), "4"), Some(json!(4)));
        assert_eq!(typed_like(&json!(3), "4.5"), None);
        assert_eq!(typed_like(&json!(1.5), "4.5"), Some(json!(4.5)));
        assert_eq!(typed_like(&json!(3), "#fff"), None);
        assert_eq!(typed_like(&json!("#2563eb"), "#000000"), Some(json!("#000000")));
        assert_eq!(typed_like(&json!("#2563eb"), "red;}body{display:none"), None);
        assert_eq!(typed_like(&json!("Hello"), "red;}"), Some(json!("red;}")));
    }
}
