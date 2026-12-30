//! Sidebar tree built from the locked registry and filtered by what the administrator may open
//! (ADR-admin-shell-ui-slot-registry, decision 3: entries the user may not open never reach the browser).
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-001
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-adr ADR-admin-shell-ui-slot-registry

use serde::Serialize;

use super::admin_path::AdminPath;
use super::registry::MenuItem;

/// One visible sidebar entry, serialized into the `menu` shared prop.
///
/// AI-DLC: unit admin-shell · story US-AUI-001
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MenuNode {
    /// Entry key, also used as the `data-testid` suffix.
    pub key: String,
    /// Translation key of the label.
    pub label: String,
    /// Icon name.
    pub icon: Option<String>,
    /// Admin path of the screen (`None` for a group).
    pub path: Option<String>,
    /// Visible links of a group.
    pub children: Vec<MenuNode>,
}

/// The sidebar for one administrator: links they may open, and groups that keep at least one such link.
///
/// `items` must come from a locked registry (sorted, two levels, valid paths); `may_open` answers whether the
/// administrator may open an admin path.
pub fn visible_menu(items: &[MenuItem], may_open: impl Fn(&AdminPath) -> bool) -> Vec<MenuNode> {
    let link_visible = |item: &MenuItem| {
        item.path
            .as_deref()
            .and_then(|path| AdminPath::parse(path).ok())
            .is_some_and(|path| may_open(&path))
    };
    items
        .iter()
        .filter(|item| item.parent.is_none())
        .filter_map(|item| {
            if item.path.is_some() {
                return link_visible(item).then(|| node(item, Vec::new()));
            }
            let children: Vec<MenuNode> = items
                .iter()
                .filter(|child| child.parent.as_deref() == Some(item.key.as_str()) && link_visible(child))
                .map(|child| node(child, Vec::new()))
                .collect();
            (!children.is_empty()).then(|| node(item, children))
        })
        .collect()
}

/// Copies an entry into a node.
fn node(item: &MenuItem, children: Vec<MenuNode>) -> MenuNode {
    MenuNode {
        key: item.key.clone(),
        label: item.label.clone(),
        icon: item.icon.clone(),
        path: item.path.clone(),
        children,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<MenuItem> {
        vec![
            MenuItem::link("dashboard", "admin.menu.dashboard", ""),
            MenuItem::link("config", "admin.menu.config", "config").parent("system"),
            MenuItem::link("info", "admin.menu.info", "server-info").parent("system"),
            MenuItem::group("system", "admin.menu.system"),
            MenuItem::group("empty", "admin.menu.empty"),
        ]
    }

    fn keys(nodes: &[MenuNode]) -> Vec<&str> {
        nodes.iter().map(|n| n.key.as_str()).collect()
    }

    #[test]
    fn everything_is_shown_to_an_administrator_who_may_open_every_screen() {
        let menu = visible_menu(&items(), |_| true);
        assert_eq!(keys(&menu), ["dashboard", "system"]);
        assert_eq!(keys(&menu[1].children), ["config", "info"]);
    }

    #[test]
    fn links_the_administrator_may_not_open_are_left_out() {
        let menu = visible_menu(&items(), |path| path.as_str() != "config");
        assert_eq!(keys(&menu[1].children), ["info"]);
    }

    #[test]
    fn groups_without_a_visible_link_are_left_out() {
        let menu = visible_menu(&items(), |path| path.as_str().is_empty());
        assert_eq!(keys(&menu), ["dashboard"]);
        assert!(visible_menu(&items(), |_| false).is_empty());
    }
}
