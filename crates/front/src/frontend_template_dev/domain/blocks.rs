//! Named blocks and hooks: which partial fills a layout position or a plugin hook.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-plugin-layout-block-views
// @aidlc-story US-TPL-storefront-plugin-hooks
// @aidlc-adr ADR-frontend-template-dev-named-blocks-and-hooks
// @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::manifest::valid_name;

/// Jinja source of a partial registered by a crate or plugin.
pub type PartialSource = Cow<'static, str>;

/// Why a registration was refused.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RegistryError {
    /// The registry no longer accepts entries (the application has booted).
    #[error("the {0} registry is locked after boot")]
    Locked(&'static str),
    /// Another owner already registered this name.
    #[error("{kind} `{name}` is already registered by `{owner}`")]
    Duplicate {
        /// `block` or `hook partial`.
        kind: &'static str,
        /// The name.
        name: String,
        /// Owner of the existing entry.
        owner: String,
    },
    /// The hook was never declared by the platform.
    #[error("hook `{0}` is not declared")]
    UnknownHook(String),
    /// Names use lowercase letters, digits and `_`.
    #[error("`{0}` is not a valid block or hook name")]
    InvalidName(String),
}

/// A block view registered by a crate or plugin (used when the active template has no `blocks/<name>.html`).
#[derive(Debug, Clone)]
pub struct BlockEntry {
    /// Who registered it (crate or plugin key).
    pub owner: String,
    /// The partial.
    pub source: PartialSource,
}

/// Block views by name.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
#[derive(Debug, Clone, Default)]
pub struct BlockRegistry {
    entries: BTreeMap<String, BlockEntry>,
    locked: bool,
}

impl BlockRegistry {
    /// Registers the partial of block `name`.
    ///
    /// # Errors
    ///
    /// [`RegistryError`] when locked, when the name is invalid or already registered.
    pub fn register(&mut self, name: &str, owner: &str, source: PartialSource) -> Result<(), RegistryError> {
        if self.locked {
            return Err(RegistryError::Locked("block"));
        }
        if !valid_name(name) {
            return Err(RegistryError::InvalidName(name.to_string()));
        }
        if let Some(existing) = self.entries.get(name) {
            return Err(RegistryError::Duplicate {
                kind: "block",
                name: name.to_string(),
                owner: existing.owner.clone(),
            });
        }
        self.entries.insert(
            name.to_string(),
            BlockEntry {
                owner: owner.to_string(),
                source,
            },
        );
        Ok(())
    }

    /// Refuses further registrations.
    pub fn lock(&mut self) {
        self.locked = true;
    }

    /// The entry of block `name`.
    pub fn get(&self, name: &str) -> Option<&BlockEntry> {
        self.entries.get(name)
    }

    /// Every registered block, by name.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &BlockEntry)> {
        self.entries.iter().map(|(name, entry)| (name.as_str(), entry))
    }
}

/// Group name of plugins (`configGroup`).
pub const PLUGINS_GROUP: &str = "Plugins";

/// The extension a partial belongs to: the partial renders only for the stores where that extension runs.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartialExtension {
    /// Group of the extension as the plugin manager spells it (`Plugins`); WHY a name: the domain layer imports no
    /// other crate's services or types, the application layer reads it as the plugin manager's group.
    pub group: String,
    /// Its key (`configKey`, `ProductRating`).
    pub key: String,
}

impl PartialExtension {
    /// A partial of plugin `key`.
    pub fn plugin(key: impl Into<String>) -> Self {
        Self {
            group: PLUGINS_GROUP.to_string(),
            key: key.into(),
        }
    }
}

/// One partial attached to a hook.
#[derive(Debug, Clone)]
pub struct HookPartial {
    /// Who registered it (a crate name, or the extension key).
    pub owner: String,
    /// The partial.
    pub source: PartialSource,
    /// The extension it belongs to; `None` for a partial of a platform crate, which always renders.
    pub extension: Option<PartialExtension>,
}

/// A hook declared by the platform: the context key its partials receive, then the partials in order.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-storefront-plugin-hooks
#[derive(Debug, Clone)]
pub struct HookSpec {
    /// Key of the screen context passed to the partials (`product`).
    pub context_key: String,
    /// Partials in registration order.
    pub partials: Vec<HookPartial>,
}

/// Plugin hooks by name, with the two hooks the PHP platform declares.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-storefront-plugin-hooks
#[derive(Debug, Clone)]
pub struct HookRegistry {
    hooks: BTreeMap<String, HookSpec>,
    locked: bool,
}

impl Default for HookRegistry {
    fn default() -> Self {
        let mut registry = Self {
            hooks: BTreeMap::new(),
            locked: false,
        };
        for (name, key) in [
            ("shop_product_detail_bottom", "product"),
            ("shop_order_detail_bottom", "order"),
        ] {
            registry.hooks.insert(
                name.to_string(),
                HookSpec {
                    context_key: key.to_string(),
                    partials: Vec::new(),
                },
            );
        }
        registry
    }
}

impl HookRegistry {
    /// Declares hook `name`, whose partials receive the screen value under `context_key`.
    ///
    /// # Errors
    ///
    /// [`RegistryError`] when locked, when a name is invalid or the hook exists.
    pub fn declare(&mut self, name: &str, context_key: &str) -> Result<(), RegistryError> {
        if self.locked {
            return Err(RegistryError::Locked("hook"));
        }
        if let Some(bad) = [name, context_key].into_iter().find(|value| !valid_name(value)) {
            return Err(RegistryError::InvalidName(bad.to_string()));
        }
        if self.hooks.contains_key(name) {
            return Err(RegistryError::Duplicate {
                kind: "hook",
                name: name.to_string(),
                owner: "platform".to_string(),
            });
        }
        self.hooks.insert(
            name.to_string(),
            HookSpec {
                context_key: context_key.to_string(),
                partials: Vec::new(),
            },
        );
        Ok(())
    }

    /// Attaches a partial of `owner` to hook `name`.
    ///
    /// # Errors
    ///
    /// [`RegistryError`] when locked, when the hook is unknown or `owner` already attached a partial to it.
    pub fn attach(&mut self, name: &str, owner: &str, source: PartialSource) -> Result<(), RegistryError> {
        self.attach_partial(name, owner, source, None)
    }

    /// Attaches a partial of `extension` to hook `name`; its owner is the extension key.
    ///
    /// # Errors
    ///
    /// As [`Self::attach`].
    ///
    /// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
    pub fn attach_extension(
        &mut self,
        name: &str,
        extension: PartialExtension,
        source: PartialSource,
    ) -> Result<(), RegistryError> {
        let owner = extension.key.clone();
        self.attach_partial(name, &owner, source, Some(extension))
    }

    /// Attaches a partial after the checks of [`Self::attach`].
    fn attach_partial(
        &mut self,
        name: &str,
        owner: &str,
        source: PartialSource,
        extension: Option<PartialExtension>,
    ) -> Result<(), RegistryError> {
        if self.locked {
            return Err(RegistryError::Locked("hook"));
        }
        let hook = self
            .hooks
            .get_mut(name)
            .ok_or_else(|| RegistryError::UnknownHook(name.to_string()))?;
        if hook.partials.iter().any(|partial| partial.owner == owner) {
            return Err(RegistryError::Duplicate {
                kind: "hook partial",
                name: name.to_string(),
                owner: owner.to_string(),
            });
        }
        hook.partials.push(HookPartial {
            owner: owner.to_string(),
            source,
            extension,
        });
        Ok(())
    }

    /// Refuses further declarations and attachments.
    pub fn lock(&mut self) {
        self.locked = true;
    }

    /// Every hook, by name.
    pub fn hooks(&self) -> impl Iterator<Item = (&str, &HookSpec)> {
        self.hooks.iter().map(|(name, spec)| (name.as_str(), spec))
    }
}

/// Kind of a layout block row.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockKind {
    /// HTML typed by an administrator, printed as is.
    Html,
    /// A named block view (`blocks/<text>.html`).
    View,
}

/// A row of `gp247_front_layout_block` already filtered by store, template and status.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutBlock {
    /// Block name (label for administrators).
    pub name: String,
    /// Layout position (`top`, `left`…).
    pub position: String,
    /// `*` or a comma list of layout keys.
    pub page: String,
    /// HTML or view.
    pub kind: BlockKind,
    /// HTML content, or the block view name.
    pub text: String,
    /// Order inside the position.
    pub sort: i32,
}

impl BlockKind {
    /// Reads the `type` column; unknown kinds are skipped by the caller.
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "html" => Some(Self::Html),
            "view" => Some(Self::View),
            _ => None,
        }
    }
}

/// Whether a block whose `page` column is `page` shows on the screen with layout key `layout_page`: `*` matches
/// every screen, otherwise the comma list must contain the key.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
pub fn page_matches(page: &str, layout_page: Option<&str>) -> bool {
    let page = page.trim();
    if page == "*" {
        return true;
    }
    layout_page.is_some_and(|key| page.split(',').any(|token| token.trim() == key))
}

/// The blocks that show on a screen, grouped by position, highest `sort` first as in PHP (then name, for stability).
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
pub fn arrange(blocks: Vec<LayoutBlock>, layout_page: Option<&str>) -> BTreeMap<String, Vec<LayoutBlock>> {
    let mut positions: BTreeMap<String, Vec<LayoutBlock>> = BTreeMap::new();
    for block in blocks
        .into_iter()
        .filter(|block| page_matches(&block.page, layout_page))
    {
        positions.entry(block.position.clone()).or_default().push(block);
    }
    for list in positions.values_mut() {
        list.sort_by(|a, b| b.sort.cmp(&a.sort).then_with(|| a.name.cmp(&b.name)));
    }
    positions
}

/// Names of the block views that show on a screen, each once and in alphabetical order: what the screen itself must
/// not print a second time.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-plugin-layout-block-views
pub fn placed_views(blocks: &[LayoutBlock], layout_page: Option<&str>) -> Vec<String> {
    let names: BTreeSet<&str> = blocks
        .iter()
        .filter(|block| block.kind == BlockKind::View && page_matches(&block.page, layout_page))
        .map(|block| block.text.as_str())
        .collect();
    names.into_iter().map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(name: &str, position: &str, page: &str, sort: i32) -> LayoutBlock {
        LayoutBlock {
            name: name.into(),
            position: position.into(),
            page: page.into(),
            kind: BlockKind::Html,
            text: name.into(),
            sort,
        }
    }

    #[test]
    fn pages_match_star_or_token() {
        assert!(page_matches("*", None));
        assert!(page_matches("front_home, shop_cart", Some("shop_cart")));
        assert!(!page_matches("front_home_extra", Some("front_home")));
        assert!(!page_matches("front_home", None));
    }

    #[test]
    fn arranges_by_position_and_sort() {
        let arranged = arrange(
            vec![
                block("b", "top", "*", 2),
                block("a", "top", "*", 2),
                block("c", "top", "front_home", 1),
                block("d", "left", "shop_cart", 0),
            ],
            Some("front_home"),
        );
        let top: Vec<_> = arranged["top"].iter().map(|b| b.name.as_str()).collect();
        assert_eq!(top, ["a", "b", "c"]);
        assert!(!arranged.contains_key("left"));
    }

    #[test]
    fn placed_views_are_the_views_of_the_page_only() {
        let view = |name: &str, page: &str| LayoutBlock {
            kind: BlockKind::View,
            ..block(name, "top", page, 0)
        };
        let blocks = [
            view("welcome", "front_home"),
            view("banner_image", "*"),
            view("welcome", "front_home"),
            view("elsewhere", "shop_cart"),
            block("html", "top", "*", 0),
        ];
        assert_eq!(placed_views(&blocks, Some("front_home")), ["banner_image", "welcome"]);
        assert_eq!(placed_views(&blocks, None), ["banner_image"]);
    }

    #[test]
    fn block_registry_refuses_duplicates_bad_names_and_late_entries() {
        let mut registry = BlockRegistry::default();
        registry.register("banner_image", "front", "x".into()).unwrap();
        assert!(matches!(
            registry.register("banner_image", "plugin", "y".into()),
            Err(RegistryError::Duplicate { owner, .. }) if owner == "front"
        ));
        assert_eq!(
            registry.register("Bad Name", "p", "z".into()),
            Err(RegistryError::InvalidName("Bad Name".into()))
        );
        registry.lock();
        assert_eq!(
            registry.register("other", "p", "z".into()),
            Err(RegistryError::Locked("block"))
        );
        assert_eq!(registry.get("banner_image").unwrap().owner, "front");
    }

    #[test]
    fn hook_registry_knows_php_hooks_and_keeps_order() {
        let mut registry = HookRegistry::default();
        registry
            .attach("shop_product_detail_bottom", "rating", "r".into())
            .unwrap();
        registry
            .attach("shop_product_detail_bottom", "faq", "f".into())
            .unwrap();
        assert!(
            registry
                .attach("shop_product_detail_bottom", "rating", "again".into())
                .is_err()
        );
        assert_eq!(
            registry.attach("nope", "x", "s".into()),
            Err(RegistryError::UnknownHook("nope".into()))
        );
        assert_eq!(
            registry.declare("front_header", "Bad Key"),
            Err(RegistryError::InvalidName("Bad Key".into()))
        );
        registry.declare("front_footer", "store").unwrap();
        assert!(registry.declare("front_footer", "store").is_err());
        let (_, spec) = registry
            .hooks()
            .find(|(name, _)| *name == "shop_product_detail_bottom")
            .unwrap();
        assert_eq!(spec.context_key, "product");
        let owners: Vec<_> = spec.partials.iter().map(|p| p.owner.as_str()).collect();
        assert_eq!(owners, ["rating", "faq"]);
        registry.lock();
        assert_eq!(registry.declare("late", "x"), Err(RegistryError::Locked("hook")));
        assert_eq!(
            registry.attach("front_footer", "x", "s".into()),
            Err(RegistryError::Locked("hook"))
        );
    }

    #[test]
    fn an_extension_partial_is_owned_by_the_extension_key() {
        let mut registry = HookRegistry::default();
        registry
            .attach_extension(
                "shop_product_detail_bottom",
                PartialExtension::plugin("ProductRating"),
                "r".into(),
            )
            .unwrap();
        registry
            .attach("shop_product_detail_bottom", "front", "f".into())
            .unwrap();
        assert!(
            registry
                .attach("shop_product_detail_bottom", "ProductRating", "again".into())
                .is_err(),
            "one partial per owner, whatever the kind"
        );
        let (_, spec) = registry
            .hooks()
            .find(|(name, _)| *name == "shop_product_detail_bottom")
            .unwrap();
        assert_eq!(spec.partials[0].owner, "ProductRating");
        assert_eq!(
            spec.partials[0].extension,
            Some(PartialExtension {
                group: "Plugins".into(),
                key: "ProductRating".into()
            })
        );
        assert_eq!(spec.partials[1].extension, None);
    }

    #[test]
    fn block_kinds_parse() {
        assert_eq!(BlockKind::parse("html"), Some(BlockKind::Html));
        assert_eq!(BlockKind::parse("view"), Some(BlockKind::View));
        assert_eq!(BlockKind::parse("page"), None);
    }
}
