//! Props every admin page receives (ADR-admin-shell-shared-props-contract); the application's Inertia
//! middleware adds them with one call to [`share_admin`].
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-inertia-react-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-shared-props-contract

use laravel::inertia::{Props, props};
use laravel::prelude::*;
use serde::Serialize;

use super::handlers::i18n;
use super::middleware::AdminStore;
use super::models::AdminUser;
use crate::admin_shell::application::admin_locale::{LOCALE_SESSION_KEY, apply_admin_locale};
use crate::admin_shell::application::core_config::HUB_PATH;
use crate::admin_shell::application::i18n::version;
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::application::system_alerts::critical_count;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::domain::menu::{MenuNode, visible_menu};
use crate::admin_shell::domain::registry::MenuItem;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::plugin_manager::application::active::ActiveExtensions;
use crate::rbac::application::access::AdminAccess;

/// What an admin page may show about the signed-in administrator (never the hash or tokens).
#[derive(Debug, Serialize)]
struct AdminSummary {
    id: String,
    name: String,
    username: String,
    avatar: Option<String>,
}

/// A header widget the administrator may see.
#[derive(Debug, Serialize)]
struct HeaderWidget {
    key: String,
    component: String,
}

/// The number in the header leading to the system alerts.
#[derive(Debug, Serialize)]
struct CriticalAlerts {
    /// `None` when nobody counted lately, which is not the same as none.
    count: Option<usize>,
}

/// Store the page works on; the store picker shows only when several stores run.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoreSummary {
    id: String,
    is_root: bool,
    scope_active: bool,
}

/// Sidebar and header widgets the administrator behind `access` may open; nothing for a guest. `extra` holds
/// the menu items of the declarative plugins running for the store.
fn visible_slots(
    registry: &AdminRegistry,
    access: &AdminAccess,
    extra: &[MenuItem],
) -> (Vec<MenuNode>, Vec<HeaderWidget>) {
    if access.subject().is_none() {
        return (Vec::new(), Vec::new());
    }
    let opens = |path: &AdminPath| access.may_view(path);
    let opens_a_tab = registry
        .config_tabs()
        .iter()
        .any(|tab| AdminPath::parse(&tab.path).is_ok_and(|path| opens(&path)));
    // WHY: the hub only forwards to a tab, so a link to it is useless — and refused — when no tab opens.
    let items: Vec<MenuItem> = registry.menu().iter().chain(extra).cloned().collect();
    let menu = visible_menu(&items, |path| opens(path) && (path.as_str() != HUB_PATH || opens_a_tab));
    let widgets = registry
        .header_widgets()
        .iter()
        .filter(|widget| AdminPath::parse(&widget.path).is_ok_and(|path| opens(&path)))
        .map(|widget| HeaderWidget {
            key: widget.key.clone(),
            component: widget.component.clone(),
        })
        .collect();
    (menu, widgets)
}

/// Shared props of an admin page; empty for a request outside the admin prefix.
///
/// # Errors
///
/// Session, cache or translation store failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-inertia-react-shell
pub async fn share_admin(request: &Request) -> laravel::Result<Props> {
    let config = laravel::config();
    let core = config.section::<CoreConfig>();
    let prefix = normalize_prefix(&core.admin_prefix);
    if !is_admin_path(&prefix, request.path()) {
        return Ok(props! {});
    }
    let admin = request.user::<AdminUser>().await?;
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let access = AdminAccess::for_user(admin.as_ref()).await?;
    let store = request
        .extension::<AdminStore>()
        .cloned()
        .unwrap_or_else(AdminStore::root);
    let plugin_menu = match (&admin, laravel::resolve::<ActiveExtensions>().await) {
        (Some(_), Ok(active)) => active.current().await.menu(store.store()),
        _ => Vec::new(),
    };
    let (menu, header_widgets) = visible_slots(&registry, &access, &plugin_menu);
    let can = access.can_view();
    let critical_alerts = match &can {
        Some(can) if can.administrator => Some(CriticalAlerts {
            count: critical_count().await,
        }),
        _ => None,
    };
    // WHY: the exact release helps an attacker pick an exploit, so only signed-in administrators see it.
    let release = admin.as_ref().map(|_| env!("CARGO_PKG_VERSION"));
    let user = admin.map(|user| AdminSummary {
        id: user.id,
        name: user.name,
        username: user.username,
        avatar: user.avatar,
    });
    // WHY: `share` runs before the handler, so binding the language here makes the handler's messages use it too.
    let session = request.session().ok();
    let chosen = session
        .as_ref()
        .and_then(|session| session.get::<String>(LOCALE_SESSION_KEY));
    let stored = chosen.clone();
    let (locale, locales) = apply_admin_locale(chosen).await?;
    // WHY: as in S-Cart PHP, the language in use is written back, so later requests skip the store lookup.
    if let Some(session) = session.as_ref().filter(|_| !locales.is_empty())
        && stored.as_deref() != Some(locale.as_str())
    {
        session.put(LOCALE_SESSION_KEY, locale.as_str());
    }
    // WHY: after the language is bound, so the notice of an expired form reads in the administrator's language.
    let page_expired = super::page_expired::notice(request).await?;
    let version = version().await?;
    // WHY: with the core routes switched off the application serves its own screens and dictionary route.
    let dictionary = if core.routes_enabled {
        Some(route!(i18n::show, locale.as_str(), version.to_string())?)
    } else {
        None
    };
    Ok(props! {
        "auth" => props! { "user" => user, "can" => can },
        "menu" => menu,
        "headerWidgets" => header_widgets,
        "criticalAlerts" => critical_alerts,
        "store" => StoreSummary {
            id: store.store().to_string(),
            is_root: store.is_root(),
            scope_active: store.scope_active(),
        },
        "locale" => locale.as_str(),
        "locales" => locales,
        "i18n" => props! { "version" => version, "url" => dictionary },
        "pageExpired" => page_expired,
        "app" => props! {
            "name" => config.app.name.clone(),
            "version" => release,
            "adminPrefix" => prefix,
        },
    })
}

/// Whether `path` is the admin prefix itself or below it (`/gp247_admin`, `/gp247_admin/config`).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-inertia-react-shell
pub fn is_admin_path(prefix: &str, path: &str) -> bool {
    prefix.is_empty()
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_below_the_admin_prefix_are_admin_pages() {
        assert!(is_admin_path("/gp247_admin", "/gp247_admin"));
        assert!(is_admin_path("/gp247_admin", "/gp247_admin/auth/login"));
        assert!(!is_admin_path("/gp247_admin", "/gp247_adminx"));
        assert!(!is_admin_path("/gp247_admin", "/"));
        assert!(is_admin_path("", "/anything"));
    }
}
