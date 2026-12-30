//! Closed vocabulary of the permissions a package declares, per tier, and the canonical form the approval hash is
//! computed over (the hash itself is computed by the application layer).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-plugin-manager-manifest-contract
// @aidlc-adr ADR-plugin-manager-declared-permission-approval

use serde::Serialize;
use serde_json::Value;

use super::errors::{PackageProblem, ProblemCode};
use super::tier::Tier;

/// `storefront.theme`: changes the storefront look (implicit for templates).
pub const THEME: &str = "storefront.theme";
/// `storefront.scripts`: the package ships `.js` / `.mjs`, or partials with script, run in the shopper's browser.
pub const SCRIPTS: &str = "storefront.scripts";
/// `storefront.external_origins`: `https://` origins scripts and styles may load from.
pub const EXTERNAL_ORIGINS: &str = "storefront.external_origins";
/// `storefront.blocks`: partials in storefront blocks and hooks.
pub const BLOCKS: &str = "storefront.blocks";
/// `admin.menu`: admin menu items.
pub const ADMIN_MENU: &str = "admin.menu";
/// `admin.config`: a configuration form writing `<Key>_*`.
pub const ADMIN_CONFIG: &str = "admin.config";
/// `lang`: language strings under the package's namespace.
pub const LANG: &str = "lang";
/// `service.webhook`: an external service may call the core back on `/ext/<key>/webhook` (B5b).
pub const SERVICE_WEBHOOK: &str = "service.webhook";

/// Most origins one package may declare.
const MAX_ORIGINS: usize = 20;

/// Permissions each tier may declare (templates hold `storefront.theme` implicitly; bundled plugins declare none —
/// they are official code compiled into the binary).
const VOCABULARY: [(&str, [bool; 3]); 8] = [
    // (name, [template, declarative, service])
    (THEME, [true, false, false]),
    (SCRIPTS, [true, true, false]),
    (EXTERNAL_ORIGINS, [true, true, false]),
    (BLOCKS, [false, true, false]),
    (ADMIN_MENU, [false, true, false]),
    (ADMIN_CONFIG, [false, true, false]),
    (LANG, [true, true, false]),
    (SERVICE_WEBHOOK, [false, false, true]),
];

/// Whether `tier` may declare `name`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn allowed_in(name: &str, tier: Tier) -> bool {
    VOCABULARY.iter().any(|(known, [template, declarative, service])| {
        *known == name
            && match tier {
                Tier::Template => *template,
                Tier::Declarative => *declarative,
                Tier::Service => *service,
                Tier::Bundled => false,
            }
    })
}

/// A normalized permission set: names sorted and unique, origins lower-case, sorted and unique.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PermissionSet {
    names: Vec<String>,
    origins: Vec<String>,
}

impl PermissionSet {
    /// Declared permission names, sorted.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Approved external origins, sorted.
    pub fn origins(&self) -> &[String] {
        &self.origins
    }

    /// Whether `name` is in the set.
    pub fn contains(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    /// Whether the set is empty.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Canonical JSON text of the set (the approval hash input; stable for equal sets).
    pub fn canonical(&self) -> String {
        let items: Vec<Value> = self
            .names
            .iter()
            .map(|name| {
                if name == EXTERNAL_ORIGINS {
                    serde_json::json!({ EXTERNAL_ORIGINS: self.origins })
                } else {
                    Value::String(name.clone())
                }
            })
            .collect();
        Value::Array(items).to_string()
    }

    /// Reads a set stored with [`Self::canonical`] (the stored form is trusted: it was checked at install).
    pub fn from_canonical(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let mut set = Self::default();
        for item in value.as_array()? {
            match item {
                Value::String(name) => set.names.push(name.clone()),
                Value::Object(map) => {
                    let origins = map.get(EXTERNAL_ORIGINS)?.as_array()?;
                    set.names.push(EXTERNAL_ORIGINS.to_string());
                    set.origins = origins.iter().filter_map(|o| o.as_str().map(String::from)).collect();
                }
                _ => return None,
            }
        }
        set.names.sort();
        set.names.dedup();
        Some(set)
    }
}

/// Parses the manifest `permissions` value for `tier`: strings, or `{"storefront.external_origins": [...]}`.
/// Templates get `storefront.theme` added. Absent (`None` / `null`) means an empty set.
///
/// # Errors
///
/// `invalid_manifest` for a malformed entry or origin; `permission_out_of_tier` for a name outside the vocabulary
/// of `tier`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
pub fn parse_permissions(value: Option<&Value>, tier: Tier) -> Result<PermissionSet, Vec<PackageProblem>> {
    let mut set = PermissionSet::default();
    let mut problems = Vec::new();
    let items = match value {
        None | Some(Value::Null) => &Vec::new(),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(vec![invalid("permissions must be an array")]),
    };
    for item in items {
        match item {
            Value::String(name) if name == EXTERNAL_ORIGINS => {
                problems.push(invalid("storefront.external_origins needs a list of origins"));
            }
            Value::String(name) => set.names.push(name.clone()),
            Value::Object(map) if map.len() == 1 && map.contains_key(EXTERNAL_ORIGINS) => {
                match parse_origins(&map[EXTERNAL_ORIGINS]) {
                    Ok(origins) => {
                        set.names.push(EXTERNAL_ORIGINS.to_string());
                        set.origins.extend(origins);
                    }
                    Err(problem) => problems.push(problem),
                }
            }
            Value::Object(map) => problems.push(PackageProblem::new(
                ProblemCode::PermissionOutOfTier,
                map.keys().cloned().collect::<Vec<_>>().join(","),
            )),
            _ => problems.push(invalid("a permission must be a string or an object")),
        }
    }
    if tier == Tier::Template {
        set.names.push(THEME.to_string());
    }
    set.names.sort();
    set.names.dedup();
    set.origins.sort();
    set.origins.dedup();
    if set.origins.len() > MAX_ORIGINS {
        problems.push(invalid("too many external origins"));
    }
    for name in set.names.iter().filter(|name| !allowed_in(name, tier)) {
        problems.push(PackageProblem::new(ProblemCode::PermissionOutOfTier, name.clone()));
    }
    if problems.is_empty() { Ok(set) } else { Err(problems) }
}

/// An `invalid_manifest` problem about `permissions`.
fn invalid(reason: &str) -> PackageProblem {
    PackageProblem::new(ProblemCode::InvalidManifest, format!("permissions: {reason}"))
}

/// Parses a list of `https://host[:port]` origins, lower-cased.
fn parse_origins(value: &Value) -> Result<Vec<String>, PackageProblem> {
    let items = value.as_array().ok_or_else(|| invalid("origins must be an array"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .and_then(normalize_origin)
                .ok_or_else(|| invalid("an origin must be https://host[:port]"))
        })
        .collect()
}

/// `https://host[:port]` in lower case, or `None`: no path, query, user, wildcard or IP-less single label.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn normalize_origin(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://")?;
    let (host, port) = match rest.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    let host_ok = !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && host
            .split('.')
            .all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'));
    let port_ok = port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.parse::<u16>().is_ok_and(|n| n > 0));
    (host_ok && port_ok).then_some(lower)
}

/// What a package uses, for the "declared enough" check.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Ships `.js` / `.mjs`, or partials that run script.
    pub scripts: bool,
    /// Ships storefront partials.
    pub blocks: bool,
    /// Declares admin menu items.
    pub menu: bool,
    /// Declares a configuration form.
    pub config: bool,
    /// Ships language files.
    pub lang: bool,
}

/// Permissions `usage` needs but `set` does not declare (`permission_undeclared`), and declared permissions the
/// package does not use (warnings).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn check_declared(set: &PermissionSet, usage: Usage) -> (Vec<PackageProblem>, Vec<String>) {
    let needs = [
        (SCRIPTS, usage.scripts),
        (BLOCKS, usage.blocks),
        (ADMIN_MENU, usage.menu),
        (ADMIN_CONFIG, usage.config),
        (LANG, usage.lang),
    ];
    let missing = needs
        .iter()
        .filter(|(name, used)| *used && !set.contains(name))
        .map(|(name, _)| PackageProblem::new(ProblemCode::PermissionUndeclared, *name))
        .collect();
    let unused = needs
        .iter()
        .filter(|(name, used)| !*used && set.contains(name))
        .map(|(name, _)| format!("permission {name} is declared but not used"))
        .collect();
    (missing, unused)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn templates_hold_the_theme_permission_and_sets_are_normalized() {
        let value = json!(["lang", {"storefront.external_origins": ["https://CDN.example.com", "https://a.example:8443"]}, "lang"]);
        let set = parse_permissions(Some(&value), Tier::Template).unwrap();
        assert_eq!(set.names(), [LANG, EXTERNAL_ORIGINS, THEME]);
        assert_eq!(set.origins(), ["https://a.example:8443", "https://cdn.example.com"]);
        let again = parse_permissions(Some(&json!([{"storefront.external_origins": ["https://a.example:8443", "https://cdn.example.com"]}, "lang"])), Tier::Template).unwrap();
        assert_eq!(set.canonical(), again.canonical());
        assert_eq!(PermissionSet::from_canonical(&set.canonical()).unwrap(), set);
        assert!(parse_permissions(None, Tier::Declarative).unwrap().is_empty());
    }

    #[test]
    fn permissions_outside_the_tier_or_vocabulary_are_refused() {
        let out = |value: Value, tier| parse_permissions(Some(&value), tier).unwrap_err();
        assert_eq!(
            out(json!(["admin.menu"]), Tier::Template)[0].code,
            ProblemCode::PermissionOutOfTier
        );
        assert_eq!(
            out(json!(["storefront.theme"]), Tier::Declarative)[0].code,
            ProblemCode::PermissionOutOfTier
        );
        assert_eq!(
            out(json!(["filesystem.write"]), Tier::Declarative)[0].detail,
            "filesystem.write"
        );
        assert_eq!(
            out(json!([{"db.raw": true}]), Tier::Declarative)[0].code,
            ProblemCode::PermissionOutOfTier
        );
        assert_eq!(
            out(json!(["lang"]), Tier::Service)[0].code,
            ProblemCode::PermissionOutOfTier
        );
        assert_eq!(
            out(json!(["service.webhook"]), Tier::Bundled)[0].code,
            ProblemCode::PermissionOutOfTier
        );
        assert_eq!(
            out(json!(["service.webhook"]), Tier::Declarative)[0].code,
            ProblemCode::PermissionOutOfTier
        );
        assert!(allowed_in(SERVICE_WEBHOOK, Tier::Service));
    }

    #[test]
    fn malformed_permissions_and_origins_are_invalid() {
        for value in [
            json!("lang"),
            json!([1]),
            json!(["storefront.external_origins"]),
            json!([{"storefront.external_origins": "https://a.example"}]),
            json!([{"storefront.external_origins": ["http://a.example"]}]),
            json!([{"storefront.external_origins": ["https://*.example"]}]),
            json!([{"storefront.external_origins": ["https://a.example/path"]}]),
            json!([{"storefront.external_origins": ["https://localhost"]}]),
            json!([{"storefront.external_origins": ["https://a.example:0"]}]),
        ] {
            let problems = parse_permissions(Some(&value), Tier::Declarative).unwrap_err();
            assert_eq!(problems[0].code, ProblemCode::InvalidManifest, "{value}");
        }
        let many: Vec<String> = (0..21).map(|i| format!("https://h{i}.example")).collect();
        let value = json!([{ "storefront.external_origins": many }]);
        assert!(parse_permissions(Some(&value), Tier::Declarative).is_err());
    }

    #[test]
    fn origins_are_https_hosts_with_an_optional_port() {
        assert_eq!(
            normalize_origin("https://Fonts.Example.com").as_deref(),
            Some("https://fonts.example.com")
        );
        assert!(normalize_origin("https://a.example:443").is_some());
        for bad in [
            "https://",
            "https://a",
            "https://a.example:",
            "https://a.example:99999",
            "https://-a.example",
            "https://user@a.example",
            "ftp://a.example",
        ] {
            assert!(normalize_origin(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn used_surfaces_must_be_declared_and_unused_ones_only_warn() {
        let set = parse_permissions(Some(&json!(["storefront.blocks", "admin.config"])), Tier::Declarative).unwrap();
        let usage = Usage {
            scripts: true,
            blocks: true,
            ..Usage::default()
        };
        let (missing, unused) = check_declared(&set, usage);
        assert_eq!(
            missing,
            vec![PackageProblem::new(ProblemCode::PermissionUndeclared, SCRIPTS)]
        );
        assert_eq!(
            unused,
            vec!["permission admin.config is declared but not used".to_string()]
        );
        assert!(from_canonical_rejects_garbage());
    }

    fn from_canonical_rejects_garbage() -> bool {
        PermissionSet::from_canonical("{").is_none() && PermissionSet::from_canonical("[1]").is_none()
    }
}
