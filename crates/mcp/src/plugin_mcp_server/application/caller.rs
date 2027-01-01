//! Who an agent works for, and what it may do: what the site allows, and the token, and the account's own rights on the admin
//! screens — all of them, for every call. Nothing of it is kept in the token, so a changed role counts from the next request on.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-rbac-tools

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::application::admin_locale::{active_languages, store_language};
use gp247_core::admin_shell::domain::admin_locale::choose_locale;
use gp247_core::admin_shell::domain::admin_path::AdminPath;
use gp247_core::admin_shell::infrastructure::middleware::AdminStore;
use gp247_core::api_sync::infrastructure::event_gate::{ReadableEvents, readable_events};
use gp247_core::compat_foundation::application::api::sessions::FoundSession;
use gp247_core::kernel::StoreId;
use gp247_core::rbac::application::access::AdminAccess;
use gp247_core::rbac::domain::decision::Decision;

use super::catalog::{Level, Screen, TOOLS, Tool};
use super::settings::McpSettings;
use super::tokens::Grant;
use crate::plugin_mcp_server::domain::mask::Mask;

/// Screen whoever uses MCP must be able to open.
pub const USE_SCREEN: &str = "mcp/tokens";

/// The administrator an agent works for.
pub struct Caller {
    /// Account.
    pub user: AdminUser,
    /// Token the agent sent.
    pub token: FoundSession,
    /// Settings of the site.
    pub settings: McpSettings,
    /// Store the account works on.
    pub store: AdminStore,
    /// Language names are told in.
    pub locale: String,
    access: AdminAccess,
}

impl Caller {
    /// `user` with the token `token`.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn new(user: AdminUser, token: FoundSession, settings: McpSettings) -> laravel::Result<Self> {
        let access = AdminAccess::for_user(Some(&user)).await?;
        // WHY the root store: without multi-store there is no other. A store plugin binds here what it binds for the screens.
        let store = AdminStore::root();
        let active = active_languages().await?;
        let codes: Vec<&str> = active.iter().map(|language| language.code.as_str()).collect();
        let default = store_language(store.store()).await?;
        let locale = choose_locale(None, default.as_deref(), &codes).as_str().to_owned();
        Ok(Self {
            user,
            token,
            settings,
            store,
            locale,
            access,
        })
    }

    /// Whether the account may open screen `path`, and change things on it when `write`.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn may_open(&self, path: &str, write: bool) -> laravel::Result<bool> {
        let path = AdminPath::parse(path).ok();
        let method = if write { "POST" } else { "GET" };
        let decision = self.access.check(Some(&self.user), method, path.as_ref(), None).await?;
        Ok(matches!(decision, Decision::Allow(_)))
    }

    /// The kinds of events the account may read.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn events(&self) -> laravel::Result<ReadableEvents> {
        Ok(readable_events(&self.access, Some(&self.user))
            .await?
            .unwrap_or_default())
    }

    /// Whether the agent may use `tool` now.
    ///
    /// # Errors
    ///
    /// Database failures. The caller must refuse then.
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-rbac-tools
    pub async fn may_use(&self, tool: &Tool) -> laravel::Result<bool> {
        if !self.settings.has(tool) || !Grant::of(&self.token).covers(tool) {
            return Ok(false);
        }
        match tool.screen {
            Screen::None => Ok(true),
            Screen::Path(path) => self.may_open(path, tool.level == Level::Write).await,
            Screen::Events => Ok(!self.events().await?.0.is_empty()),
        }
    }

    /// The tools the agent may use, in the order of the catalog.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-rbac-tools
    pub async fn tools(&self) -> laravel::Result<Vec<&'static Tool>> {
        let mut usable = Vec::new();
        for tool in &TOOLS {
            if self.may_use(tool).await? {
                usable.push(tool);
            }
        }
        Ok(usable)
    }

    /// The store queries keep to; all of them at the root.
    pub fn only_store(&self) -> Option<StoreId> {
        self.store.record_filter().cloned()
    }

    /// How contact details are told.
    pub fn mask(&self) -> Mask {
        Mask {
            reveal: self.settings.reveals_contacts(),
        }
    }
}
