//! The shared `gp247.json` manifest (spec: S-Cart PHP docs, logical design `plugin-manager_manifest-contract`), as
//! the Rust platform reads it: common keys, `manifestVersion` N / N-1, `platforms`, `tier`, `permissions`,
//! `capabilities`, the declarative `admin` section and `jinja`. Parsing is pure; every problem is collected.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-manifest-contract
// @aidlc-story US-PLG-per-store-plugin-config
// @aidlc-adr ADR-plugin-manager-manifest-tier-sections

use serde_json::{Map, Value};

use super::errors::{PackageProblem, ProblemCode};
use super::manifest_admin::read_admin;
use super::permissions::{PermissionSet, parse_permissions};
use super::tier::{ExtensionGroup, RESERVED_TIERS, Tier};
use super::version::Version;

/// Newest `manifestVersion` this core reads.
pub const MANIFEST_VERSION: u64 = 1;
/// Oldest `manifestVersion` this core still reads (N-1; equal to N while only version 1 exists).
pub const OLDEST_MANIFEST_VERSION: u64 = 1;
/// Largest manifest file, in bytes.
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;
/// Longest display string (`name`, `auth`, `link`…).
pub(super) const MAX_TEXT: usize = 255;
/// Longest `gp247_admin_config.key`: `<Key>_installed_version` and `<Key>_<param>` must fit.
pub const MAX_CONFIG_KEY_LEN: usize = 50;
/// Suffix of the row holding the converged data version (PHP).
pub const INSTALLED_VERSION_SUFFIX: &str = "_installed_version";
/// Longest `configKey` this platform stores (`<Key>_installed_version` fits in 50 characters).
pub const MAX_KEY_LEN: usize = MAX_CONFIG_KEY_LEN - INSTALLED_VERSION_SUFFIX.len();
/// Most menu items, sections or fields a declarative manifest may declare.
pub(super) const MAX_ITEMS: usize = 50;

/// Root keys this platform reads.
const KNOWN_KEYS: [&str; 20] = [
    "name",
    "image",
    "auth",
    "email",
    "link",
    "configGroup",
    "configKey",
    "configCode",
    "version",
    "requireCore",
    "requireGp247Extensions",
    "minUpdateFrom",
    "storeScope",
    "manifestVersion",
    "platforms",
    "tier",
    "permissions",
    "capabilities",
    "admin",
    "licensed",
];
/// Root keys read by PHP only; ignored without a warning.
const PHP_ONLY_KEYS: [&str; 6] = [
    "requireComposerPackages",
    "requireLivewire",
    "requirePackages",
    "requireExtensions",
    "requireUpdateFrom",
    "platform",
];
/// Keys read later by Rust units that do not exist yet; ignored with a warning.
const LATER_KEYS: [&str; 2] = ["dataTables", "personalData"];

/// Platforms a package declares (`platforms`).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// S-Cart PHP.
    Php,
    /// S-Cart Rust.
    Rust,
}

/// Where an extension's configuration and on/off state live (`storeScope`).
///
/// AI-DLC: unit plugin-manager · story US-PLG-per-store-plugin-config
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreScope {
    /// One state for every store.
    Global,
    /// A state per store.
    Store,
}

/// A capability a service / bundled extension provides.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityDecl {
    /// Capability name (`payment`, `shipping`…).
    pub name: String,
    /// Spec version implemented.
    pub version: u32,
    /// Optional features.
    pub features: Vec<String>,
}

/// One admin menu item of a declarative plugin; it opens the plugin's configuration page.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuDecl {
    /// Item key, unique in the plugin.
    pub key: String,
    /// Translation key of the label.
    pub label: String,
    /// Icon name.
    pub icon: Option<String>,
    /// Key of the registry group the item goes under (`None`: top level).
    pub parent: Option<String>,
    /// Sort order.
    pub order: i64,
}

/// Kind of a declared configuration field (the `ConfigFormSpec` vocabulary).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldDecl {
    /// One line of text.
    Text,
    /// Several lines of text.
    Textarea,
    /// A whole number.
    Number,
    /// On / off.
    Bool,
    /// One of `(value, label key)`.
    Select(Vec<(String, String)>),
    /// A secret, stored encrypted and never sent back to the browser.
    Secret,
}

/// One declared configuration field; it is stored as `<Key>_<param>`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFieldDecl {
    /// Parameter name (the stored key is `<Key>_<param>`).
    pub param: String,
    /// Translation key of the label.
    pub label: String,
    /// Translation key of a help line.
    pub hint: Option<String>,
    /// Kind.
    pub kind: FieldDecl,
    /// Value shown while nothing is stored.
    pub default: String,
    /// Kept in the GLOBAL row even when the plugin is per store.
    pub global: bool,
}

/// One section of the declared configuration form.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigSectionDecl {
    /// Identifier (`a-z 0-9 _ -`).
    pub id: String,
    /// Translation key of the title.
    pub title: String,
    /// Fields in order.
    pub fields: Vec<ConfigFieldDecl>,
}

/// The `admin` section of a declarative plugin.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdminDecl {
    /// Menu items.
    pub menu: Vec<MenuDecl>,
    /// Configuration form sections (empty: no form).
    pub config: Vec<ConfigSectionDecl>,
}

/// A manifest checked against the shared spec.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    /// `manifestVersion`.
    pub manifest_version: u64,
    /// `configGroup`.
    pub group: ExtensionGroup,
    /// `tier`.
    pub tier: Tier,
    /// `configKey`.
    pub key: String,
    /// `configCode`.
    pub code: String,
    /// `name` (falls back to the key).
    pub name: String,
    /// `version`.
    pub version: Version,
    /// `image`, `auth`, `email`, `link` (display only).
    pub image: Option<String>,
    /// Author.
    pub auth: Option<String>,
    /// Author e-mail.
    pub email: Option<String>,
    /// Home page.
    pub link: Option<String>,
    /// `requireCore` lines.
    pub require_core: Vec<String>,
    /// `requireGp247Extensions` keys.
    pub require_extensions: Vec<String>,
    /// `minUpdateFrom` (`None`: no floor).
    pub min_update_from: Option<Version>,
    /// `storeScope`.
    pub store_scope: StoreScope,
    /// Declared permissions.
    pub permissions: PermissionSet,
    /// Declared capabilities (service / bundled only).
    pub capabilities: Vec<CapabilityDecl>,
    /// Paid extension needing a per-plugin license (shared spec §3, B5b).
    pub licensed: bool,
    /// Declarative admin surfaces.
    pub admin: AdminDecl,
    /// `jinja` as written (the template tier reads it through the template engine).
    pub jinja: Option<Value>,
}

/// A manifest and the warnings found while reading it.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedManifest {
    /// The manifest.
    pub manifest: Manifest,
    /// Ignored keys and similar notes.
    pub warnings: Vec<String>,
}

/// Whether `key` is a valid `configKey`: a letter, then 1–63 letters, digits, `_` or `-`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
pub fn valid_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    (2..=64).contains(&bytes.len())
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

/// Whether `id` is 1–50 of `a-z 0-9 _ -` (menu keys, section ids, parameter names).
pub(super) fn valid_ident(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 50
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Whether `text` is a translation key or icon name: 1–120 of `A-Z a-z 0-9 _ . - :` and spaces.
pub(super) fn valid_label(text: &str) -> bool {
    !text.is_empty() && text.len() <= 120 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-: ".contains(&b))
}

/// Collects problems while reading one manifest.
pub(super) struct Reader<'a> {
    pub(super) root: &'a Map<String, Value>,
    problems: Vec<PackageProblem>,
    warnings: Vec<String>,
}

impl<'a> Reader<'a> {
    /// Records an `invalid_manifest` problem.
    pub(super) fn invalid(&mut self, detail: impl Into<String>) {
        self.problems
            .push(PackageProblem::new(ProblemCode::InvalidManifest, detail));
    }

    /// A required non-empty string of at most [`MAX_TEXT`] characters.
    fn required(&mut self, key: &str) -> Option<String> {
        if matches!(self.root.get(key), None | Some(Value::Null)) {
            self.invalid(format!("{key} is required"));
            return None;
        }
        let value = self.optional(key)?;
        if value.is_empty() {
            self.invalid(format!("{key} must not be empty"));
            return None;
        }
        Some(value)
    }

    /// An optional string of at most [`MAX_TEXT`] characters.
    fn optional(&mut self, key: &str) -> Option<String> {
        match self.root.get(key) {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) if text.chars().count() <= MAX_TEXT && !text.chars().any(char::is_control) => {
                Some(text.trim().to_string())
            }
            Some(_) => {
                self.invalid(format!("{key} must be a string of at most {MAX_TEXT} characters"));
                None
            }
        }
    }

    /// An optional array of strings (each checked by `ok`).
    fn strings(&mut self, key: &str, ok: impl Fn(&str) -> bool) -> Vec<String> {
        match self.root.get(key) {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) if items.len() <= MAX_ITEMS => {
                let values: Option<Vec<String>> = items
                    .iter()
                    .map(|item| item.as_str().filter(|s| ok(s)).map(String::from))
                    .collect();
                values.unwrap_or_else(|| {
                    self.invalid(format!("{key} must list valid strings"));
                    Vec::new()
                })
            }
            Some(_) => {
                self.invalid(format!("{key} must be an array of strings"));
                Vec::new()
            }
        }
    }
}

/// Reads `bytes` as a manifest for this (Rust) platform.
///
/// # Errors
///
/// Every problem found: `invalid_manifest`, `manifest_version_unsupported`, `platform_unsupported`,
/// `type_mismatch`, `permission_out_of_tier`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
pub fn parse(bytes: &[u8]) -> Result<ParsedManifest, Vec<PackageProblem>> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(vec![PackageProblem::new(
            ProblemCode::InvalidManifest,
            "gp247.json is too large",
        )]);
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|_| {
        vec![PackageProblem::new(
            ProblemCode::InvalidManifest,
            "gp247.json is not valid JSON",
        )]
    })?;
    let Value::Object(root) = value else {
        return Err(vec![PackageProblem::new(
            ProblemCode::InvalidManifest,
            "gp247.json must be an object",
        )]);
    };
    let mut reader = Reader {
        root: &root,
        problems: Vec::new(),
        warnings: Vec::new(),
    };
    note_unread_keys(&mut reader);
    if !read_platforms(&mut reader) {
        return Err(reader.problems);
    }
    let manifest_version = read_manifest_version(&mut reader);
    let group = reader.required("configGroup").and_then(|text| {
        ExtensionGroup::parse(&text).or_else(|| {
            reader.invalid("configGroup must be Plugins or Templates");
            None
        })
    });
    let tier = read_tier(&mut reader, group);
    let key = reader.required("configKey").filter(|key| {
        if !valid_key(key) {
            reader.invalid("configKey must be a letter then 1-63 letters, digits, _ or -");
            false
        } else if key.len() > MAX_KEY_LEN {
            reader.invalid(format!(
                "configKey must be at most {MAX_KEY_LEN} characters on this platform"
            ));
            false
        } else {
            true
        }
    });
    let code = reader.required("configCode");
    let version = reader.required("version").and_then(|text| {
        Version::parse(&text).or_else(|| {
            reader.invalid("version must be MAJOR.MINOR[.PATCH]");
            None
        })
    });
    let name = reader.optional("name");
    let (image, auth, email, link) = (
        reader.optional("image"),
        reader.optional("auth"),
        reader.optional("email"),
        reader.optional("link"),
    );
    let require_core = reader.strings("requireCore", |s| !s.is_empty() && s.len() <= 20);
    let require_extensions = reader.strings("requireGp247Extensions", valid_key);
    let min_update_from = read_min_update_from(&mut reader);
    let store_scope = read_store_scope(&mut reader);
    let tier_known = tier.unwrap_or(Tier::Declarative);
    let permissions = match parse_permissions(root.get("permissions"), tier_known) {
        Ok(set) => set,
        Err(problems) => {
            reader.problems.extend(problems);
            PermissionSet::default()
        }
    };
    let capabilities = read_capabilities(&mut reader, tier_known);
    let licensed = match reader.root.get("licensed") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => {
            reader.invalid("licensed must be true or false");
            false
        }
    };
    let admin = read_admin(&mut reader, tier_known);
    let jinja = read_jinja(&mut reader, tier_known);
    if let Some(key) = &key {
        let too_long = admin
            .config
            .iter()
            .flat_map(|section| &section.fields)
            .find(|field| key.len() + 1 + field.param.len() > MAX_CONFIG_KEY_LEN);
        if let Some(field) = too_long {
            reader.invalid(format!(
                "admin.config field {} makes the stored key longer than {MAX_CONFIG_KEY_LEN} characters",
                field.param
            ));
        }
    }
    match (group, tier, key, code, version) {
        (Some(group), Some(tier), Some(key), Some(code), Some(version)) if reader.problems.is_empty() => {
            Ok(ParsedManifest {
                manifest: Manifest {
                    manifest_version,
                    group,
                    tier,
                    name: name.filter(|n| !n.is_empty()).unwrap_or_else(|| key.clone()),
                    key,
                    code,
                    version,
                    image,
                    auth,
                    email,
                    link,
                    require_core,
                    require_extensions,
                    min_update_from,
                    store_scope,
                    permissions,
                    capabilities,
                    licensed,
                    admin,
                    jinja,
                },
                warnings: reader.warnings,
            })
        }
        _ => Err(reader.problems),
    }
}

/// Warns about root keys this platform does not read; refuses `extends`.
fn note_unread_keys(reader: &mut Reader<'_>) {
    let keys: Vec<String> = reader.root.keys().cloned().collect();
    for key in keys {
        if key == "jinja" || KNOWN_KEYS.contains(&key.as_str()) || PHP_ONLY_KEYS.contains(&key.as_str()) {
            continue;
        }
        if key == "extends" {
            reader.invalid("extends (child templates) is not supported on this platform");
        } else if LATER_KEYS.contains(&key.as_str()) {
            reader
                .warnings
                .push(format!("{key} is ignored on this platform for now"));
        } else {
            let shown: String = key.chars().take(60).collect();
            reader.warnings.push(format!("unknown key {shown} is ignored"));
        }
    }
}

/// Reads `platforms`; `false` when the package cannot run on Rust (nothing else is worth reporting then).
fn read_platforms(reader: &mut Reader<'_>) -> bool {
    match reader.root.get("platforms") {
        None | Some(Value::Null) => {
            reader
                .problems
                .push(PackageProblem::new(ProblemCode::PlatformUnsupported, "php"));
            false
        }
        Some(Value::Array(items)) => {
            let mut platforms = Vec::new();
            for item in items {
                match item.as_str() {
                    Some("php") => platforms.push(Platform::Php),
                    Some("rust") => platforms.push(Platform::Rust),
                    _ => {
                        reader.invalid("platforms must list php and / or rust");
                        return false;
                    }
                }
            }
            if platforms.contains(&Platform::Rust) {
                true
            } else {
                reader
                    .problems
                    .push(PackageProblem::new(ProblemCode::PlatformUnsupported, "php"));
                false
            }
        }
        Some(_) => {
            reader.invalid("platforms must be an array");
            false
        }
    }
}

/// Reads `manifestVersion` (required for Rust packages).
fn read_manifest_version(reader: &mut Reader<'_>) -> u64 {
    match reader.root.get("manifestVersion") {
        None | Some(Value::Null) => {
            reader.invalid("manifestVersion is required for rust packages");
            MANIFEST_VERSION
        }
        Some(Value::Number(n)) if n.as_u64().is_some() => {
            let version = n.as_u64().unwrap_or_default();
            if !(OLDEST_MANIFEST_VERSION..=MANIFEST_VERSION).contains(&version) {
                reader.problems.push(PackageProblem::new(
                    ProblemCode::ManifestVersionUnsupported,
                    version.to_string(),
                ));
            }
            version
        }
        Some(_) => {
            reader.invalid("manifestVersion must be a whole number");
            MANIFEST_VERSION
        }
    }
}

/// Reads `tier` (required for Rust packages) and checks it against `configGroup`.
fn read_tier(reader: &mut Reader<'_>, group: Option<ExtensionGroup>) -> Option<Tier> {
    let tier = reader.required("tier").and_then(|text| {
        Tier::parse(&text).or_else(|| {
            if RESERVED_TIERS.contains(&text.as_str()) {
                reader
                    .problems
                    .push(PackageProblem::new(ProblemCode::TierUnsupported, text));
            } else {
                reader.invalid("tier must be template, declarative, service or bundled");
            }
            None
        })
    })?;
    if let Some(group) = group
        && tier.group() != group
    {
        reader.problems.push(PackageProblem::new(
            ProblemCode::TypeMismatch,
            format!("tier {tier} does not belong to {group}"),
        ));
    }
    Some(tier)
}

/// Reads `minUpdateFrom` (`""` means no floor).
fn read_min_update_from(reader: &mut Reader<'_>) -> Option<Version> {
    let text = reader.optional("minUpdateFrom")?;
    if text.is_empty() {
        return None;
    }
    Version::parse(&text).or_else(|| {
        reader.invalid("minUpdateFrom must be empty or MAJOR.MINOR[.PATCH]");
        None
    })
}

/// Reads `storeScope` (default `global`).
fn read_store_scope(reader: &mut Reader<'_>) -> StoreScope {
    match reader.optional("storeScope").as_deref() {
        None | Some("global") => StoreScope::Global,
        Some("store") => StoreScope::Store,
        Some(_) => {
            reader.invalid("storeScope must be global or store");
            StoreScope::Global
        }
    }
}

/// An object's keys outside `allowed`, joined for a message.
pub(super) fn unknown_keys(map: &Map<String, Value>, allowed: &[&str]) -> Option<String> {
    let unknown: Vec<String> = map
        .keys()
        .filter(|k| !allowed.contains(&k.as_str()))
        .map(|k| k.chars().take(60).collect())
        .collect();
    (!unknown.is_empty()).then(|| unknown.join(","))
}

/// Reads `capabilities` (service / bundled only).
fn read_capabilities(reader: &mut Reader<'_>, tier: Tier) -> Vec<CapabilityDecl> {
    let items = match reader.root.get("capabilities") {
        None | Some(Value::Null) => return Vec::new(),
        Some(Value::Array(items)) if items.is_empty() => return Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => {
            reader.invalid("capabilities must be an array");
            return Vec::new();
        }
    };
    if !matches!(tier, Tier::Service | Tier::Bundled) {
        reader.invalid(format!("capabilities are not allowed for the {tier} tier"));
        return Vec::new();
    }
    let mut out = Vec::new();
    for item in &items {
        match capability(item) {
            Some(decl) => out.push(decl),
            None => reader.invalid("a capability is {name, version, features} with known keys only"),
        }
    }
    out
}

/// One capability entry.
fn capability(item: &Value) -> Option<CapabilityDecl> {
    let map = item.as_object()?;
    if unknown_keys(map, &["name", "version", "features"]).is_some() {
        return None;
    }
    let name = map.get("name")?.as_str().filter(|n| valid_ident(n))?.to_string();
    let version = u32::try_from(map.get("version")?.as_u64()?).ok().filter(|v| *v > 0)?;
    let features = match map.get("features") {
        None => Vec::new(),
        Some(Value::Array(list)) => list
            .iter()
            .map(|f| f.as_str().filter(|f| valid_ident(f)).map(String::from))
            .collect::<Option<Vec<_>>>()?,
        Some(_) => return None,
    };
    Some(CapabilityDecl {
        name,
        version,
        features,
    })
}

/// Reads `jinja`: required (an object) for templates; for declarative plugins only `blocks` / `hooks` lists.
fn read_jinja(reader: &mut Reader<'_>, tier: Tier) -> Option<Value> {
    let value = reader.root.get("jinja").filter(|v| !v.is_null()).cloned();
    match (tier, &value) {
        (Tier::Template, Some(Value::Object(_))) => value,
        (Tier::Template, _) => {
            reader.invalid("jinja is required for templates");
            None
        }
        (_, None) => None,
        (Tier::Declarative, Some(Value::Object(map))) => {
            let lists_ok = map.values().all(|v| {
                v.as_array()
                    .is_some_and(|items| items.iter().all(|i| i.as_str().is_some_and(valid_ident)))
            });
            if unknown_keys(map, &["blocks", "hooks"]).is_some() || !lists_ok {
                reader.invalid("jinja of a declarative plugin may only list blocks and hooks");
                None
            } else {
                value
            }
        }
        (_, Some(_)) => {
            reader.invalid(format!("jinja is not allowed for the {tier} tier"));
            None
        }
    }
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
