//! Unit tests of the shared manifest reader.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-manifest-contract

use serde_json::{Value, json};

use super::*;

/// A valid declarative manifest.
fn plugin() -> Value {
    json!({
        "manifestVersion": 1,
        "platforms": ["php", "rust"],
        "tier": "declarative",
        "configGroup": "Plugins",
        "configKey": "Banner",
        "configCode": "Other",
        "name": "Banner",
        "version": "1.2",
        "storeScope": "store",
        "permissions": ["admin.menu", "admin.config", "lang"],
        "admin": {
            "menu": [{"key": "settings", "label": "ext.Banner.menu", "icon": "fa fa-flag", "parent": "extension", "order": 5}],
            "config": {"sections": [{"id": "main", "title": "ext.Banner.title", "fields": [
                {"key": "text", "label": "ext.Banner.text", "type": "text", "default": "Hi"},
                {"key": "token", "label": "ext.Banner.token", "type": "secret", "scope": "global"},
                {"key": "size", "label": "ext.Banner.size", "type": "select", "options": [{"value": "s", "label": "ext.Banner.small"}]},
                {"key": "on", "label": "ext.Banner.on", "type": "bool", "default": true},
                {"key": "count", "label": "ext.Banner.count", "type": "number", "default": 3}
            ]}]}
        }
    })
}

/// A valid template manifest.
fn template() -> Value {
    json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "template", "configGroup": "Templates",
        "configKey": "Light", "configCode": "Light", "version": "2.0.1", "jinja": {"dataMap": "1"}
    })
}

/// Parses `value`.
fn read(value: &Value) -> Result<ParsedManifest, Vec<PackageProblem>> {
    parse(value.to_string().as_bytes())
}

/// Codes of the problems of `value`.
fn codes(value: &Value) -> Vec<ProblemCode> {
    read(value).unwrap_err().iter().map(|p| p.code).collect()
}

/// `base` with `key` set to `v` (or removed when `v` is null).
fn with(mut base: Value, key: &str, v: Value) -> Value {
    if v.is_null() {
        base.as_object_mut().unwrap().remove(key);
    } else {
        base[key] = v;
    }
    base
}

#[test]
fn a_declarative_manifest_is_read_with_its_admin_surfaces() {
    let parsed = read(&plugin()).unwrap();
    let m = &parsed.manifest;
    assert_eq!(
        (m.group, m.tier, m.key.as_str()),
        (ExtensionGroup::Plugins, Tier::Declarative, "Banner")
    );
    assert_eq!(m.version.as_str(), "1.2");
    assert_eq!(m.store_scope, StoreScope::Store);
    assert_eq!(m.admin.menu[0].parent.as_deref(), Some("extension"));
    let fields = &m.admin.config[0].fields;
    assert_eq!(fields.len(), 5);
    assert!(fields[1].global && fields[1].kind == FieldDecl::Secret);
    assert_eq!(fields[3].default, "1");
    assert_eq!(fields[4].default, "3");
    assert!(parsed.warnings.is_empty());
}

#[test]
fn a_template_manifest_holds_the_theme_permission_and_its_jinja_section() {
    let m = read(&template()).unwrap().manifest;
    assert_eq!(m.tier, Tier::Template);
    assert!(m.permissions.contains(super::super::permissions::THEME));
    assert_eq!(m.name, "Light");
    assert!(m.jinja.is_some());
    assert_eq!(m.store_scope, StoreScope::Global);
}

#[test]
fn missing_required_keys_and_wrong_types_are_invalid() {
    for key in [
        "configGroup",
        "configKey",
        "configCode",
        "version",
        "tier",
        "manifestVersion",
    ] {
        assert!(
            codes(&with(plugin(), key, Value::Null)).contains(&ProblemCode::InvalidManifest),
            "{key}"
        );
    }
    for (key, value) in [
        ("configKey", json!(["Banner"])),
        ("configKey", json!("1Banner")),
        ("configKey", json!("B")),
        ("version", json!(1.2)),
        ("version", json!("1")),
        ("name", json!(5)),
        ("storeScope", json!("site")),
        ("minUpdateFrom", json!("x")),
        ("requireCore", json!("1.0")),
        ("requireGp247Extensions", json!(["bad key"])),
        ("configGroup", json!("Modules")),
        ("tier", json!("native")),
        ("manifestVersion", json!("1")),
    ] {
        assert_eq!(
            codes(&with(plugin(), key, value.clone())),
            [ProblemCode::InvalidManifest],
            "{key}={value}"
        );
    }
    assert_eq!(parse(b"{").unwrap_err()[0].code, ProblemCode::InvalidManifest);
    assert_eq!(parse(b"[]").unwrap_err()[0].code, ProblemCode::InvalidManifest);
    assert_eq!(
        parse(&vec![b' '; MAX_MANIFEST_BYTES + 1]).unwrap_err()[0].code,
        ProblemCode::InvalidManifest
    );
}

#[test]
fn manifest_versions_outside_n_and_n_minus_one_are_unsupported() {
    for version in [0, 2, 99] {
        assert_eq!(
            codes(&with(plugin(), "manifestVersion", json!(version))),
            [ProblemCode::ManifestVersionUnsupported]
        );
    }
}

#[test]
fn packages_without_rust_in_platforms_are_unsupported() {
    assert_eq!(
        codes(&with(plugin(), "platforms", Value::Null)),
        [ProblemCode::PlatformUnsupported]
    );
    assert_eq!(
        codes(&with(plugin(), "platforms", json!(["php"]))),
        [ProblemCode::PlatformUnsupported]
    );
    assert_eq!(
        codes(&with(plugin(), "platforms", json!(["rust", "go"]))),
        [ProblemCode::InvalidManifest]
    );
    assert_eq!(
        codes(&with(plugin(), "platforms", json!("rust"))),
        [ProblemCode::InvalidManifest]
    );
}

#[test]
fn a_tier_outside_its_group_is_a_type_mismatch() {
    assert_eq!(
        codes(&with(plugin(), "tier", json!("template"))).first(),
        Some(&ProblemCode::TypeMismatch)
    );
    assert_eq!(
        codes(&with(template(), "configGroup", json!("Plugins"))),
        [ProblemCode::TypeMismatch]
    );
}

#[test]
fn surfaces_of_another_tier_are_refused() {
    let caps = json!([{"name": "payment", "version": 1}]);
    assert_eq!(
        codes(&with(plugin(), "capabilities", caps)),
        [ProblemCode::InvalidManifest]
    );
    assert_eq!(
        codes(&with(template(), "admin", json!({"menu": []}))),
        [ProblemCode::InvalidManifest]
    );
    assert_eq!(
        codes(&with(template(), "jinja", Value::Null)),
        [ProblemCode::InvalidManifest]
    );
    assert_eq!(
        codes(&with(plugin(), "jinja", json!({"dataMap": "1"}))),
        [ProblemCode::InvalidManifest]
    );
    let ok = read(&with(plugin(), "jinja", json!({"blocks": ["top"], "hooks": []}))).unwrap();
    assert!(ok.manifest.jinja.is_some());
    assert!(read(&with(plugin(), "capabilities", json!([]))).is_ok());
    assert_eq!(
        codes(&with(plugin(), "permissions", json!(["storefront.theme"]))),
        [ProblemCode::PermissionOutOfTier]
    );
}

#[test]
fn unknown_keys_inside_security_sections_are_refused() {
    let mut menu_extra = plugin();
    menu_extra["admin"]["menu"][0]["url"] = json!("https://evil.example");
    let mut admin_extra = plugin();
    admin_extra["admin"]["routes"] = json!([]);
    let mut field_extra = plugin();
    field_extra["admin"]["config"]["sections"][0]["fields"][0]["sql"] = json!("x");
    let mut bad_type = plugin();
    bad_type["admin"]["config"]["sections"][0]["fields"][0]["type"] = json!("html");
    let mut dup_param = plugin();
    dup_param["admin"]["config"]["sections"][0]["fields"][1]["key"] = json!("text");
    let mut secret_default = plugin();
    secret_default["admin"]["config"]["sections"][0]["fields"][1]["default"] = json!("pw");
    let mut options_on_text = plugin();
    options_on_text["admin"]["config"]["sections"][0]["fields"][0]["options"] = json!([]);
    let mut dup_menu = plugin();
    let item = dup_menu["admin"]["menu"][0].clone();
    dup_menu["admin"]["menu"].as_array_mut().unwrap().push(item);
    for (name, value) in [
        ("menu_extra", menu_extra),
        ("admin_extra", admin_extra),
        ("field_extra", field_extra),
        ("bad_type", bad_type),
        ("dup_param", dup_param),
        ("secret_default", secret_default),
        ("options_on_text", options_on_text),
        ("dup_menu", dup_menu),
    ] {
        assert_eq!(codes(&value), [ProblemCode::InvalidManifest], "{name}");
    }
    let mut cap_extra = with(plugin(), "tier", json!("service"));
    cap_extra["admin"] = Value::Null;
    cap_extra["permissions"] = json!([]);
    cap_extra["capabilities"] = json!([{"name": "payment", "version": 1, "exec": "x"}]);
    assert_eq!(codes(&cap_extra), [ProblemCode::InvalidManifest]);
    cap_extra["capabilities"] = json!([{"name": "payment", "version": 2, "features": ["refund"]}]);
    assert_eq!(read(&cap_extra).unwrap().manifest.capabilities[0].features, ["refund"]);
}

#[test]
fn unknown_and_later_root_keys_only_warn_and_extends_is_refused() {
    let mut value = plugin();
    value["somethingNew"] = json!(1);
    value["dataTables"] = json!(["x"]);
    value["requireComposerPackages"] = json!(["a/b"]);
    value["platform"] = json!("store");
    let warnings = read(&value).unwrap().warnings;
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("somethingNew")));
    assert_eq!(
        codes(&with(template(), "extends", json!("GP247Front"))),
        [ProblemCode::InvalidManifest]
    );
}

#[test]
fn optional_keys_are_read() {
    let mut value = plugin();
    value["minUpdateFrom"] = json!("1.0");
    value["requireCore"] = json!(["1.x"]);
    value["requireGp247Extensions"] = json!(["Other"]);
    value["name"] = json!("");
    let m = read(&value).unwrap().manifest;
    assert_eq!(m.min_update_from.unwrap().as_str(), "1.0");
    assert_eq!(m.require_core, ["1.x"]);
    assert_eq!(m.require_extensions, ["Other"]);
    assert_eq!(m.name, "Banner");
    assert!(
        read(&with(plugin(), "minUpdateFrom", json!("")))
            .unwrap()
            .manifest
            .min_update_from
            .is_none()
    );
}

#[test]
fn every_problem_is_collected() {
    let value = json!({"manifestVersion": 3, "platforms": ["rust"], "configGroup": "Plugins", "version": "x"});
    let found = codes(&value);
    assert!(found.contains(&ProblemCode::ManifestVersionUnsupported));
    assert!(
        found.iter().filter(|c| **c == ProblemCode::InvalidManifest).count() >= 3,
        "{found:?}"
    );
    assert!(valid_key("Ab") && !valid_key(&format!("A{}", "b".repeat(64))));
}

#[test]
fn keys_must_fit_the_configuration_table() {
    let long_key = format!("A{}", "b".repeat(MAX_KEY_LEN));
    assert_eq!(
        codes(&with(plugin(), "configKey", json!(long_key))),
        [ProblemCode::InvalidManifest]
    );
    let mut long_param = plugin();
    long_param["configKey"] = json!(format!("A{}", "b".repeat(MAX_KEY_LEN - 1)));
    long_param["admin"]["config"]["sections"][0]["fields"][0]["key"] = json!("x".repeat(20));
    assert_eq!(codes(&long_param), [ProblemCode::InvalidManifest]);
}
