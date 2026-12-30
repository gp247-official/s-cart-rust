//! Registry of admin UI slots: menu items, configuration hub tabs, dashboard and header widgets, password
//! audiences, and the admin paths each crate serves (ADR-admin-shell-ui-slot-registry).
//!
//! Crates register in their provider's `register`; once every provider ran, the registry is locked. Locking
//! checks keys, paths and references and reports every problem at once, so a misconfigured crate stops the
//! application at start instead of failing when someone clicks.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-story US-admin-shell-config-hub-tab-registry
// @aidlc-story US-UI-005
// @aidlc-story US-admin-shell-password-policy-audiences
// @aidlc-story US-admin-shell-server-info-gp247-versions
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-ui-slot-registry

use std::collections::HashSet;

use super::admin_path::{AdminPath, AdminPathError, AdminPathPattern};
use super::config_form::ConfigFormSpec;
use super::media_library::MediaCategory;
use super::password_policy::PasswordPolicy;
use super::route_rule::{DeclaredRoute, RouteFlags, RouteRule, overlaps};
use super::server_info::{Gp247Package, sort_packages};

/// Longest slot key, in bytes.
const MAX_KEY_LEN: usize = 100;
/// Columns of the dashboard grid.
pub const DASHBOARD_COLUMNS: u8 = 12;

/// A sidebar entry: a group (no path) or a link to an admin screen, optionally inside a group.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    /// Unique key (`config`, `shop.orders`).
    pub key: String,
    /// Key of the group the link belongs to.
    pub parent: Option<String>,
    /// Translation key of the label.
    pub label: String,
    /// Icon name understood by the React icon set.
    pub icon: Option<String>,
    /// Admin path of the screen; `None` for a group. Also the permission URI of the entry.
    pub path: Option<String>,
    /// Position among siblings (ascending, then key).
    pub order: i32,
}

impl MenuItem {
    /// A group that holds links.
    pub fn group(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            parent: None,
            label: label.into(),
            icon: None,
            path: None,
            order: 0,
        }
    }

    /// A link to the admin screen at `path` (relative to the admin prefix).
    pub fn link(key: impl Into<String>, label: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            path: Some(path.into()),
            ..Self::group(key, label)
        }
    }

    /// Places the link inside the group `parent`.
    #[must_use]
    pub fn parent(mut self, parent: impl Into<String>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    /// Sets the icon.
    #[must_use]
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Sets the position among siblings.
    #[must_use]
    pub fn order(mut self, order: i32) -> Self {
        self.order = order;
        self
    }
}

/// A tab of the configuration hub, rendering the Inertia page `page` (`<crate>::<page>`).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-hub-tab-registry
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigTab {
    /// Unique key, also the tab's segment in the URL.
    pub key: String,
    /// Translation key of the label.
    pub label: String,
    /// Admin path of the tab's screen; the permission URI of the tab.
    pub path: String,
    /// Position (ascending, then key).
    pub order: i32,
}

impl ConfigTab {
    /// A tab showing the screen at `path`.
    pub fn new(key: impl Into<String>, label: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            path: path.into(),
            order: 0,
        }
    }

    /// Sets the position.
    #[must_use]
    pub fn order(mut self, order: i32) -> Self {
        self.order = order;
        self
    }
}

/// A widget: a React component `<crate>::<Component>` shown on the dashboard or in the header to whoever may
/// open `path`.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Widget {
    /// Unique key within its slot.
    pub key: String,
    /// React component, `<crate>::<Component>`.
    pub component: String,
    /// Admin path whose permission the widget needs.
    pub path: String,
    /// Columns out of [`DASHBOARD_COLUMNS`] (dashboard only).
    pub width: u8,
    /// Position (ascending, then key).
    pub order: i32,
}

impl Widget {
    /// A full-width widget.
    pub fn new(key: impl Into<String>, component: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            component: component.into(),
            path: path.into(),
            width: DASHBOARD_COLUMNS,
            order: 0,
        }
    }

    /// Sets the width in dashboard columns.
    #[must_use]
    pub fn width(mut self, width: u8) -> Self {
        self.width = width;
        self
    }

    /// Sets the position.
    #[must_use]
    pub fn order(mut self, order: i32) -> Self {
        self.order = order;
        self
    }
}

/// An account audience whose password policy the owner sets on the Password policy screen.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordAudience {
    /// Key used in the setting names (`admin` → `admin_password_min`).
    pub key: String,
    /// Translation key of the section title.
    pub label: String,
    /// Policy used until the owner saves one.
    pub defaults: PasswordPolicy,
    /// Position of the section (ascending, then key).
    pub order: i32,
}

/// An entity whose records may carry custom fields: the table name stored in a definition's `type` and the
/// translation key shown on the definition screen (ADR-shop-admin-custom-field-seam).
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFieldEntity {
    /// Table name (`gp247_shop_product`), the definitions' `type`.
    pub table: String,
    /// Translation key of the entity's name.
    pub label: String,
}

impl CustomFieldEntity {
    /// Records of `table`, shown as translation key `label`.
    pub fn new(table: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            table: table.into(),
            label: label.into(),
        }
    }
}

/// Slot of the registry, named in errors.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    /// Sidebar entries.
    Menu,
    /// Configuration hub tabs.
    ConfigTab,
    /// Declarative configuration forms.
    ConfigForm,
    /// Dashboard widgets.
    DashboardWidget,
    /// Header widgets.
    HeaderWidget,
    /// Password audiences.
    PasswordAudience,
    /// GP247 crates shown on the Server info screen.
    Package,
    /// Declared admin routes.
    Route,
    /// Label groups sent to the admin client.
    TranslationPrefix,
    /// Entities whose records carry custom fields.
    CustomFieldEntity,
    /// Categories of the media library.
    MediaCategory,
}

/// A problem found while locking the registry.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    /// A key is empty, too long or holds characters outside `[a-z0-9_.:-]`.
    #[error("{kind:?} key `{key}` must be 1-100 characters of a-z, 0-9, `_`, `.`, `:` or `-`")]
    InvalidKey {
        /// Slot.
        kind: SlotKind,
        /// Offending key.
        key: String,
    },
    /// Two entries of one slot share a key.
    #[error("{kind:?} key `{key}` is registered twice")]
    Duplicate {
        /// Slot.
        kind: SlotKind,
        /// Duplicated key.
        key: String,
    },
    /// A path or route pattern is malformed.
    #[error("{kind:?} `{key}` has an invalid path: {source}")]
    InvalidPath {
        /// Slot.
        kind: SlotKind,
        /// Entry key (or the pattern for routes).
        key: String,
        /// Why the path was refused.
        source: AdminPathError,
    },
    /// An entry points at an admin path no crate declared as a route.
    #[error("{kind:?} `{key}` points at `{path}`, which no admin route declares")]
    UndeclaredPath {
        /// Slot.
        kind: SlotKind,
        /// Entry key.
        key: String,
        /// Undeclared path.
        path: String,
    },
    /// A menu link names a group that does not exist or is itself a link or a nested group.
    #[error("menu entry `{key}` names parent `{parent}`, which is not a top-level group")]
    InvalidParent {
        /// Entry key.
        key: String,
        /// Named parent.
        parent: String,
    },
    /// A menu group has a parent: menus have two levels.
    #[error("menu group `{0}` cannot sit inside another group")]
    NestedGroup(String),
    /// A component or page name is not `<crate>::<name>`.
    #[error("{kind:?} `{key}` names `{name}`, which is not `<crate>::<name>`")]
    InvalidComponent {
        /// Slot.
        kind: SlotKind,
        /// Entry key.
        key: String,
        /// Offending name.
        name: String,
    },
    /// A dashboard widget is wider than the grid or has no width.
    #[error("dashboard widget `{key}` has width {width}; use 1-12 columns")]
    InvalidWidth {
        /// Entry key.
        key: String,
        /// Offending width.
        width: u8,
    },
    /// The key of a media category cannot be a folder name.
    #[error("media category `{0}` must be 1-30 characters of a-z, 0-9, `_` or `-`, and not `thumbs`")]
    InvalidMediaCategory(String),
    /// A configuration form the generic screen cannot show.
    #[error("configuration form `{key}`: {problem}")]
    InvalidConfigForm {
        /// Form key.
        key: String,
        /// What is wrong.
        problem: String,
    },
    /// Two declared patterns cover a common path with different permission flags (ADR-rbac-admin-route-fence).
    #[error("admin routes `{first}` and `{second}` overlap with different permission flags")]
    ConflictingRouteFlags {
        /// First pattern.
        first: String,
        /// Second pattern.
        second: String,
    },
    /// A pattern is always allowed yet restricted to administrators or closed to `view.all`.
    #[error("admin route `{0}` cannot be always allowed and restricted at once")]
    ContradictoryRouteFlags(String),
    /// A crate shown on the Server info screen is not `gp247-<name>` or its version is not a release number.
    #[error("package `{name}` {version}: name must be `gp247-<name>` and version a release number")]
    InvalidPackage {
        /// Crate name.
        name: String,
        /// Declared version.
        version: String,
    },
}

/// Label groups every admin screen reads; crates add theirs with [`RegistryBuilder::translation_prefix`].
pub const FIXED_TRANSLATION_PREFIXES: [&str; 4] = ["admin.", "action.", "validation.", "ext."];

/// Collects registrations from every crate until [`RegistryBuilder::lock`].
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, Default)]
pub struct RegistryBuilder {
    routes: Vec<RouteRule>,
    public_routes: Vec<String>,
    menu: Vec<MenuItem>,
    config_tabs: Vec<ConfigTab>,
    config_forms: Vec<ConfigFormSpec>,
    dashboard: Vec<Widget>,
    header: Vec<Widget>,
    audiences: Vec<PasswordAudience>,
    packages: Vec<Gp247Package>,
    translation_prefixes: Vec<String>,
    custom_field_entities: Vec<CustomFieldEntity>,
    media_categories: Vec<MediaCategory>,
}

impl RegistryBuilder {
    /// Declares admin paths a crate serves to logged-in administrators (`config`, `config/*`).
    pub fn routes<I, S>(&mut self, patterns: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.routes.extend(patterns.into_iter().map(RouteRule::new));
        self
    }

    /// Declares an admin path pattern with permission flags (administrator only, closed to `view.all`, always
    /// allowed, how the Permissions screen offers it).
    pub fn route(&mut self, rule: RouteRule) -> &mut Self {
        self.routes.push(rule);
        self
    }

    /// Declares admin paths anyone may open (login, password reset).
    pub fn public_routes<I, S>(&mut self, patterns: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.public_routes.extend(patterns.into_iter().map(Into::into));
        self
    }

    /// Adds a sidebar entry.
    pub fn menu(&mut self, item: MenuItem) -> &mut Self {
        self.menu.push(item);
        self
    }

    /// Adds a configuration hub tab.
    pub fn config_tab(&mut self, tab: ConfigTab) -> &mut Self {
        self.config_tabs.push(tab);
        self
    }

    /// Adds a configuration form, served by the generic screen at `config/<key>`.
    pub fn config_form(&mut self, form: ConfigFormSpec) -> &mut Self {
        self.config_forms.push(form);
        self
    }

    /// Adds a dashboard widget.
    pub fn dashboard_widget(&mut self, widget: Widget) -> &mut Self {
        self.dashboard.push(widget);
        self
    }

    /// Adds a header widget.
    pub fn header_widget(&mut self, widget: Widget) -> &mut Self {
        self.header.push(widget);
        self
    }

    /// Adds a password audience.
    pub fn password_audience(&mut self, audience: PasswordAudience) -> &mut Self {
        self.audiences.push(audience);
        self
    }

    /// Declares a GP247 crate and the version it was compiled at, for the Server info screen; a crate passes
    /// `env!("CARGO_PKG_VERSION")`.
    pub fn package(&mut self, package: Gp247Package) -> &mut Self {
        self.packages.push(package);
        self
    }

    /// Declares a label group (`product.`) the crate's admin screens read, so the admin client gets its texts
    /// (ADR-admin-shell-admin-client-i18n); one lowercase segment ending with a dot.
    pub fn translation_prefix(&mut self, prefix: impl Into<String>) -> &mut Self {
        self.translation_prefixes.push(prefix.into());
        self
    }

    /// Declares an entity whose records may carry custom fields (one line per entity, no change to the core).
    pub fn custom_field_entity(&mut self, entity: CustomFieldEntity) -> &mut Self {
        self.custom_field_entities.push(entity);
        self
    }

    /// Declares a category of the media library: a folder of the media tree with what it accepts
    /// (ADR-admin-shell-media-manager).
    pub fn media_category(&mut self, category: MediaCategory) -> &mut Self {
        self.media_categories.push(category);
        self
    }

    /// Checks every registration and returns the locked registry, entries sorted by order then key.
    ///
    /// # Errors
    ///
    /// Returns every [`RegistryError`] found; the application must not start with any of them.
    pub fn lock(self) -> Result<Registry, Vec<RegistryError>> {
        let mut errors = Vec::new();
        let mut registry = self.check(&mut errors);
        if !errors.is_empty() {
            return Err(errors);
        }
        registry.sort();
        Ok(registry)
    }

    /// Checks every slot, normalizing paths in place, and records each problem in `errors`.
    fn check(self, errors: &mut Vec<RegistryError>) -> Registry {
        let routes = parse_route_rules(&self.routes, errors);
        let public_routes = parse_patterns(&self.public_routes, errors);
        let declared = |path: &AdminPath| routes.iter().any(|route| route.pattern.covers(path));
        let mut menu = self.menu;
        check_menu(&mut menu, &declared, errors);
        let mut config_tabs = self.config_tabs;
        check_keys(SlotKind::ConfigTab, config_tabs.iter().map(|t| t.key.as_str()), errors);
        for tab in &mut config_tabs {
            normalize_path(SlotKind::ConfigTab, &tab.key, &mut tab.path, &declared, errors);
        }
        check_config_forms(&self.config_forms, errors);
        let mut dashboard = self.dashboard;
        let mut header = self.header;
        check_widgets(SlotKind::DashboardWidget, &mut dashboard, &declared, errors);
        check_widgets(SlotKind::HeaderWidget, &mut header, &declared, errors);
        check_keys(
            SlotKind::PasswordAudience,
            self.audiences.iter().map(|a| a.key.as_str()),
            errors,
        );
        check_packages(&self.packages, errors);
        let translation_prefixes = check_prefixes(self.translation_prefixes, errors);
        check_keys(
            SlotKind::CustomFieldEntity,
            self.custom_field_entities.iter().map(|e| e.table.as_str()),
            errors,
        );
        check_media_categories(&self.media_categories, errors);
        Registry {
            routes,
            public_routes,
            menu,
            config_tabs,
            config_forms: self.config_forms,
            dashboard,
            header,
            audiences: self.audiences,
            packages: self.packages,
            translation_prefixes,
            custom_field_entities: self.custom_field_entities,
            media_categories: self.media_categories,
        }
    }
}

/// The locked registry: read-only, shared by every request.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, Default)]
pub struct Registry {
    routes: Vec<DeclaredRoute>,
    public_routes: Vec<AdminPathPattern>,
    menu: Vec<MenuItem>,
    config_tabs: Vec<ConfigTab>,
    config_forms: Vec<ConfigFormSpec>,
    dashboard: Vec<Widget>,
    header: Vec<Widget>,
    audiences: Vec<PasswordAudience>,
    packages: Vec<Gp247Package>,
    translation_prefixes: Vec<String>,
    custom_field_entities: Vec<CustomFieldEntity>,
    media_categories: Vec<MediaCategory>,
}

impl Registry {
    /// Sorts every slot by order then key, and the GP247 crates in Server info order.
    fn sort(&mut self) {
        sort(&mut self.menu, |m| (m.order, m.key.clone()));
        sort(&mut self.config_tabs, |t| (t.order, t.key.clone()));
        sort(&mut self.config_forms, |f| f.key.clone());
        sort(&mut self.dashboard, |w| (w.order, w.key.clone()));
        sort(&mut self.header, |w| (w.order, w.key.clone()));
        sort(&mut self.audiences, |a| (a.order, a.key.clone()));
        sort_packages(&mut self.packages);
        sort(&mut self.custom_field_entities, |e| e.table.clone());
        sort(&mut self.media_categories, |c| (c.order, c.key.clone()));
    }

    /// Whether some crate declared `path` as an admin route for logged-in administrators.
    pub fn declares(&self, path: &AdminPath) -> bool {
        self.routes.iter().any(|route| route.pattern.covers(path))
    }

    /// The permission flags of `path`, or `None` when no crate declared it. Overlapping patterns carry the same
    /// flags (checked when locking), so the first covering pattern answers.
    pub fn route_flags(&self, path: &AdminPath) -> Option<RouteFlags> {
        // WHY the restricted one first: `config/email` may be closed to all but administrators inside an open `config/*`.
        let mut covering = self.routes.iter().filter(|route| route.pattern.covers(path));
        let first = covering.next()?;
        Some(
            std::iter::once(first)
                .chain(covering)
                .find(|route| route.flags.administrator_only)
                .unwrap_or(first)
                .flags,
        )
    }

    /// Every declared admin route pattern with its flags, in declaration order.
    pub fn declared_routes(&self) -> &[DeclaredRoute] {
        &self.routes
    }

    /// Whether `path` is open to guests (login, password reset).
    pub fn is_public(&self, path: &AdminPath) -> bool {
        self.public_routes.iter().any(|pattern| pattern.covers(path))
    }

    /// Sidebar entries, sorted.
    pub fn menu(&self) -> &[MenuItem] {
        &self.menu
    }

    /// Configuration hub tabs, sorted.
    pub fn config_tabs(&self) -> &[ConfigTab] {
        &self.config_tabs
    }

    /// Configuration forms, sorted by key.
    pub fn config_forms(&self) -> &[ConfigFormSpec] {
        &self.config_forms
    }

    /// The configuration form `key`, if registered.
    pub fn config_form(&self, key: &str) -> Option<&ConfigFormSpec> {
        self.config_forms.iter().find(|form| form.key == key)
    }

    /// Dashboard widgets, sorted.
    pub fn dashboard_widgets(&self) -> &[Widget] {
        &self.dashboard
    }

    /// Header widgets, sorted.
    pub fn header_widgets(&self) -> &[Widget] {
        &self.header
    }

    /// Password audiences, sorted.
    pub fn password_audiences(&self) -> &[PasswordAudience] {
        &self.audiences
    }

    /// GP247 crates compiled into the site, in Server info order.
    pub fn packages(&self) -> &[Gp247Package] {
        &self.packages
    }

    /// Label groups the crates declared, sorted, beyond the fixed `admin.` / `action.` / `validation.`.
    pub fn translation_prefixes(&self) -> &[String] {
        &self.translation_prefixes
    }

    /// Entities whose records carry custom fields, sorted by table.
    pub fn custom_field_entities(&self) -> &[CustomFieldEntity] {
        &self.custom_field_entities
    }

    /// Categories of the media library.
    pub fn media_categories(&self) -> &[MediaCategory] {
        &self.media_categories
    }

    /// The media category `key`.
    pub fn media_category(&self, key: &str) -> Option<&MediaCategory> {
        self.media_categories.iter().find(|category| category.key == key)
    }

    /// The password audience `key`, if registered.
    pub fn password_audience(&self, key: &str) -> Option<&PasswordAudience> {
        self.audiences.iter().find(|audience| audience.key == key)
    }
}

/// Form keys the hub serves itself (`config/custom` is the Custom config screen).
const RESERVED_CONFIG_FORM_KEYS: &[&str] = &["custom"];

/// Checks configuration form keys and specs, recording each problem.
fn check_config_forms(forms: &[ConfigFormSpec], errors: &mut Vec<RegistryError>) {
    check_keys(SlotKind::ConfigForm, forms.iter().map(|f| f.key.as_str()), errors);
    for form in forms {
        if RESERVED_CONFIG_FORM_KEYS.contains(&form.key.as_str()) {
            errors.push(RegistryError::InvalidConfigForm {
                key: form.key.clone(),
                problem: format!("form key `{}` is reserved by the configuration hub", form.key),
            });
        }
        errors.extend(
            form.problems()
                .into_iter()
                .map(|problem| RegistryError::InvalidConfigForm {
                    key: form.key.clone(),
                    problem,
                }),
        );
    }
}

/// Parses route patterns, recording malformed ones.
fn parse_patterns(raw: &[String], errors: &mut Vec<RegistryError>) -> Vec<AdminPathPattern> {
    raw.iter()
        .filter_map(|pattern| match AdminPathPattern::parse(pattern) {
            Ok(parsed) => Some(parsed),
            Err(source) => {
                errors.push(RegistryError::InvalidPath {
                    kind: SlotKind::Route,
                    key: pattern.clone(),
                    source,
                });
                None
            }
        })
        .collect()
}

/// Parses declared route patterns with their flags; records malformed patterns, contradictory flags and
/// overlapping patterns whose flags differ, unless the narrower one only keeps more people out.
fn parse_route_rules(rules: &[RouteRule], errors: &mut Vec<RegistryError>) -> Vec<DeclaredRoute> {
    let mut declared: Vec<DeclaredRoute> = Vec::with_capacity(rules.len());
    for rule in rules {
        let Some(pattern) = parse_patterns(std::slice::from_ref(&rule.pattern), errors).pop() else {
            continue;
        };
        if rule.flags.contradictory() {
            errors.push(RegistryError::ContradictoryRouteFlags(pattern.to_string()));
        }
        declared.push(DeclaredRoute {
            pattern,
            flags: rule.flags,
        });
    }
    for (index, first) in declared.iter().enumerate() {
        for second in &declared[index + 1..] {
            if !first.flags.enforces_like(&second.flags)
                && overlaps(&first.pattern, &second.pattern)
                && !tightens(first, second)
                && !tightens(second, first)
            {
                errors.push(RegistryError::ConflictingRouteFlags {
                    first: first.pattern.to_string(),
                    second: second.pattern.to_string(),
                });
            }
        }
    }
    declared
}

/// Whether `inner` lies inside the wildcard `outer` and differs from it only by being for administrators alone.
fn tightens(inner: &DeclaredRoute, outer: &DeclaredRoute) -> bool {
    let within = outer.pattern.is_wildcard() && overlaps(&inner.pattern, &outer.pattern) && {
        let (inner, outer) = (inner.pattern.base(), outer.pattern.base());
        inner.len() > outer.len()
    };
    let open = RouteFlags {
        administrator_only: false,
        ..inner.flags
    };
    within && inner.flags.administrator_only && open.enforces_like(&outer.flags)
}

/// Whether `key` is a valid slot key.
fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_LEN
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | ':' | '-'))
}

/// Records invalid and duplicated keys of one slot.
fn check_keys<'a>(kind: SlotKind, keys: impl Iterator<Item = &'a str>, errors: &mut Vec<RegistryError>) {
    let mut seen = HashSet::new();
    for key in keys {
        if !valid_key(key) {
            errors.push(RegistryError::InvalidKey {
                kind,
                key: key.to_string(),
            });
        } else if !seen.insert(key) {
            errors.push(RegistryError::Duplicate {
                kind,
                key: key.to_string(),
            });
        }
    }
}

/// Normalizes `path` in place and records it when malformed or undeclared.
fn normalize_path(
    kind: SlotKind,
    key: &str,
    path: &mut String,
    declared: &impl Fn(&AdminPath) -> bool,
    errors: &mut Vec<RegistryError>,
) {
    match AdminPath::parse(path) {
        Ok(parsed) if declared(&parsed) => *path = parsed.as_str().to_string(),
        Ok(parsed) => errors.push(RegistryError::UndeclaredPath {
            kind,
            key: key.to_string(),
            path: parsed.as_str().to_string(),
        }),
        Err(source) => errors.push(RegistryError::InvalidPath {
            kind,
            key: key.to_string(),
            source,
        }),
    }
}

/// Checks menu keys, paths and the two-level group structure.
fn check_menu(menu: &mut [MenuItem], declared: &impl Fn(&AdminPath) -> bool, errors: &mut Vec<RegistryError>) {
    check_keys(SlotKind::Menu, menu.iter().map(|m| m.key.as_str()), errors);
    let groups: HashSet<String> = menu
        .iter()
        .filter(|m| m.path.is_none() && m.parent.is_none())
        .map(|m| m.key.clone())
        .collect();
    for item in menu.iter_mut() {
        if item.path.is_none() && item.parent.is_some() {
            errors.push(RegistryError::NestedGroup(item.key.clone()));
        }
        if let Some(parent) = &item.parent
            && !groups.contains(parent)
        {
            errors.push(RegistryError::InvalidParent {
                key: item.key.clone(),
                parent: parent.clone(),
            });
        }
        if let Some(path) = item.path.as_mut() {
            normalize_path(SlotKind::Menu, &item.key, path, declared, errors);
        }
    }
}

/// Label groups one segment long (`[a-z][a-z0-9_]*.`), deduplicated and sorted, without the fixed ones.
fn check_prefixes(prefixes: Vec<String>, errors: &mut Vec<RegistryError>) -> Vec<String> {
    let valid = |p: &str| {
        p.strip_suffix('.').is_some_and(|name| {
            name.starts_with(|c: char| c.is_ascii_lowercase())
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
    };
    let mut kept: Vec<String> = Vec::new();
    for prefix in prefixes {
        if !valid(&prefix) {
            errors.push(RegistryError::InvalidKey {
                kind: SlotKind::TranslationPrefix,
                key: prefix,
            });
        } else if !FIXED_TRANSLATION_PREFIXES.contains(&prefix.as_str()) && !kept.contains(&prefix) {
            kept.push(prefix);
        }
    }
    kept.sort();
    kept
}

/// Checks that every media category has a folder name of its own.
fn check_media_categories(categories: &[MediaCategory], errors: &mut Vec<RegistryError>) {
    for category in categories.iter().filter(|c| !MediaCategory::valid_key(&c.key)) {
        errors.push(RegistryError::InvalidMediaCategory(category.key.clone()));
    }
    let valid = categories
        .iter()
        .map(|c| c.key.as_str())
        .filter(|key| MediaCategory::valid_key(key));
    check_keys(SlotKind::MediaCategory, valid, errors);
}

/// Records invalid and duplicated GP247 crates.
fn check_packages(packages: &[Gp247Package], errors: &mut Vec<RegistryError>) {
    let mut seen = HashSet::new();
    for package in packages {
        if !package.is_valid() {
            errors.push(RegistryError::InvalidPackage {
                name: package.name.clone(),
                version: package.version.clone(),
            });
        } else if !seen.insert(package.name.as_str()) {
            errors.push(RegistryError::Duplicate {
                kind: SlotKind::Package,
                key: package.name.clone(),
            });
        }
    }
}

/// Checks widget keys, components, paths and widths.
fn check_widgets(
    kind: SlotKind,
    widgets: &mut [Widget],
    declared: &impl Fn(&AdminPath) -> bool,
    errors: &mut Vec<RegistryError>,
) {
    check_keys(kind, widgets.iter().map(|w| w.key.as_str()), errors);
    for widget in widgets.iter_mut() {
        if !is_component_name(&widget.component) {
            errors.push(RegistryError::InvalidComponent {
                kind,
                key: widget.key.clone(),
                name: widget.component.clone(),
            });
        }
        if kind == SlotKind::DashboardWidget && !(1..=DASHBOARD_COLUMNS).contains(&widget.width) {
            errors.push(RegistryError::InvalidWidth {
                key: widget.key.clone(),
                width: widget.width,
            });
        }
        normalize_path(kind, &widget.key, &mut widget.path, declared, errors);
    }
}

/// Whether `name` is `<crate>::<name>` with a plain crate directory and a non-empty name.
pub fn is_component_name(name: &str) -> bool {
    name.split_once("::").is_some_and(|(krate, rest)| {
        !krate.is_empty()
            && krate.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            && !rest.is_empty()
            && rest.split('/').all(|segment| {
                !segment.is_empty()
                    && segment
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            })
    })
}

/// Sorts entries by a key, keeping registration order for ties (none remain: keys are unique).
fn sort<T, K: Ord>(items: &mut [T], key: impl Fn(&T) -> K) {
    items.sort_by_key(key);
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
