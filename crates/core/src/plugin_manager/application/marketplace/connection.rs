//! The connection of this site to the marketplace: the license `register-license` gives to the site's address,
//! kept encrypted with the configuration. Before it exists nothing is sent to the marketplace.
// @aidlc-unit plugin-manager
// @aidlc-story US-CLI-register-license
// @aidlc-story US-PLG-002
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use std::fmt;

use laravel::db::{self, col, values};
use laravel::http::client::reqwest::Url;
use serde::Serialize;

use super::client::{MarketplaceClient, MarketplaceError, site_address};
use super::config::MarketplaceConfig;
use super::updates::forget_update_check;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::application::lifecycle_support::{LifecycleError, LifecycleResult, log_outcome};
use crate::plugin_manager::application::records::{Actor, CONFIG_TABLE};
use crate::plugin_manager::application::trusted_keys::load_trusted_keys;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};

/// Configuration key of the connection license (PHP keeps it as `GP247_API_LICENSE` in `.env`).
pub const CONNECTION_KEY: &str = "marketplace_connection";
/// `group` and `code` of its row.
const CONNECTION_GROUP: &str = "Marketplace";

/// A connection license; never shown, never logged.
///
/// AI-DLC: unit plugin-manager · story US-CLI-register-license
#[derive(Clone, PartialEq, Eq)]
pub struct Connection(String);

impl Connection {
    /// The connection with `license`, `None` when it is blank.
    pub fn new(license: &str) -> Option<Self> {
        let license = license.trim();
        (!license.is_empty()).then(|| Self(license.to_string()))
    }

    /// The license, for the request header only.
    pub(super) fn license(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Connection {
    /// Hides the license.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Connection(<redacted>)")
    }
}

/// How far this site can use the marketplace.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Readiness {
    /// No usable address: nothing is offered.
    Off,
    /// An administrator must connect the site first.
    NotConnected,
    /// The catalog can be read, but this binary holds no marketplace key to check a package with.
    NoKeys,
    /// Packages can be installed.
    Ready,
}

impl Readiness {
    /// Why nothing can be installed online, `None` when it can.
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-002
    pub const fn blocker(self) -> Option<ProblemCode> {
        match self {
            Self::Off => Some(ProblemCode::MarketplaceOff),
            Self::NotConnected => Some(ProblemCode::MarketplaceNotConnected),
            Self::NoKeys => Some(ProblemCode::MarketplaceNoKeys),
            Self::Ready => None,
        }
    }
}

/// What the screens show of the connection.
///
/// AI-DLC: unit plugin-manager · story US-CLI-register-license
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionView {
    /// How far the marketplace can be used.
    pub readiness: Readiness,
    /// Address the site is (or would be) registered with.
    pub site: String,
    /// That address names this machine only, so the connection would not hold for the real shop.
    pub local_site: bool,
    /// The license comes from `GP247_API_LICENSE`: connecting or disconnecting here would change nothing.
    pub from_environment: bool,
}

/// The connection in use: `GP247_API_LICENSE` when set, else the one an administrator registered.
///
/// # Errors
///
/// Configuration failures.
///
/// AI-DLC: unit plugin-manager · story US-CLI-register-license
pub async fn connection(config: &MarketplaceConfig) -> laravel::Result<Option<Connection>> {
    if let Some(connection) = config.api_license.as_deref().and_then(Connection::new) {
        return Ok(Some(connection));
    }
    let stored = laravel::resolve::<CoreConfigRepository>()
        .await?
        .get(&StoreId::global(), CONNECTION_KEY)
        .await?;
    Ok(stored.as_deref().and_then(Connection::new))
}

/// The settings and the connection, or why the marketplace cannot be asked.
pub(in crate::plugin_manager) async fn connected()
-> laravel::Result<Result<(MarketplaceConfig, Connection), MarketplaceError>> {
    let config = laravel::config().section::<MarketplaceConfig>().clone();
    if !config.enabled() {
        return Ok(Err(MarketplaceError::Off));
    }
    Ok(match connection(&config).await? {
        Some(connection) => Ok((config, connection)),
        None => Err(MarketplaceError::NotConnected),
    })
}

/// How far this site can use the marketplace now.
///
/// # Errors
///
/// Database and configuration failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
pub async fn readiness() -> laravel::Result<Readiness> {
    Ok(match connected().await? {
        Err(MarketplaceError::Off) => Readiness::Off,
        Err(_) => Readiness::NotConnected,
        Ok(_) if load_trusted_keys().await?.marketplace_ready() => Readiness::Ready,
        Ok(_) => Readiness::NoKeys,
    })
}

/// The connection as the screens show it.
///
/// # Errors
///
/// Database and configuration failures.
///
/// AI-DLC: unit plugin-manager · story US-CLI-register-license
pub async fn connection_view() -> laravel::Result<ConnectionView> {
    let site = site_address();
    let config = laravel::config();
    let set = config.section::<MarketplaceConfig>().api_license.as_deref();
    Ok(ConnectionView {
        from_environment: set.and_then(Connection::new).is_some(),
        readiness: readiness().await?,
        local_site: names_this_machine(&site),
        site,
    })
}

/// Registers this site's address and keeps the license it gets, replacing an earlier one.
///
/// # Errors
///
/// `marketplace_off`, `marketplace_unreachable`, `marketplace_refused`, `marketplace_bad_response`;
/// `secret_key_missing` when the license could not be kept encrypted; database failures.
///
/// AI-DLC: unit plugin-manager · story US-CLI-register-license
pub async fn connect(actor: &Actor) -> LifecycleResult<()> {
    let result = register(actor).await;
    log_outcome(actor, "market_connected", ("", "", None), None, &result).await;
    result
}

/// The steps of [`connect`].
async fn register(actor: &Actor) -> LifecycleResult<()> {
    let config = laravel::config().section::<MarketplaceConfig>().clone();
    // WHY first: a site that cannot keep a secret must not register an address it then forgets.
    ensure_secrets_can_be_kept().await?;
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let client = laravel::resolve::<MarketplaceClient>().await?;
    let license = client
        .register(&config)
        .await
        .map_err(|error| LifecycleError::from(PackageProblem::from(error)))?;
    let sealed = repository.seal(&license).map_err(laravel::Error::from)?;
    let now = laravel::now();
    db::table(CONFIG_TABLE)
        .upsert(
            [values! {
                group: CONNECTION_GROUP,
                code: CONNECTION_KEY,
                key: CONNECTION_KEY,
                value: sealed.as_str(),
                security: 1_i32,
                store_id: StoreId::GLOBAL,
                sort: 0_i32,
                created_at: now.clone(),
                updated_at: now,
            }],
            ["key", "store_id"],
            ["value", "security", "updated_at"],
        )
        .await?;
    repository
        .invalidate(&StoreId::global())
        .await
        .map_err(laravel::Error::from)?;
    forget_update_check().await;
    tracing::info!(admin = ?actor.admin_id, "this site is connected to the marketplace");
    Ok(())
}

/// Refuses when this site has no key to encrypt a license with.
pub(in crate::plugin_manager) async fn ensure_secrets_can_be_kept() -> LifecycleResult<()> {
    laravel::resolve::<CoreConfigRepository>()
        .await?
        .seal("probe")
        .map(|_| ())
        .map_err(|_| LifecycleError::refused(ProblemCode::SecretKeyMissing, "GP247_SECRET_KEY"))
}

/// Forgets the stored connection; nothing is sent to the marketplace afterwards.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-CLI-register-license
pub async fn disconnect(actor: &Actor) -> LifecycleResult<()> {
    let result = async {
        db::table(CONFIG_TABLE)
            .filter(col("key").eq(CONNECTION_KEY))
            .filter(col("store_id").eq(StoreId::GLOBAL))
            .delete()
            .await?;
        laravel::resolve::<CoreConfigRepository>()
            .await?
            .invalidate(&StoreId::global())
            .await
            .map_err(laravel::Error::from)?;
        forget_update_check().await;
        Ok(())
    }
    .await;
    log_outcome(actor, "market_disconnected", ("", "", None), None, &result).await;
    result
}

/// Whether `address` only means something on this machine.
fn names_this_machine(address: &str) -> bool {
    Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .is_none_or(|host| matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]") || host.ends_with(".localhost"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_never_prints_its_license() {
        let connection = Connection::new(" GPLA.abc ").unwrap();
        assert_eq!(connection.license(), "GPLA.abc");
        assert!(!format!("{connection:?}").contains("GPLA"));
        assert!(Connection::new("  ").is_none());
    }

    #[test]
    fn addresses_of_this_machine_are_recognized() {
        for local in [
            "http://localhost:8000",
            "http://127.0.0.1",
            "http://[::1]:80",
            "http://shop.localhost",
            "junk",
        ] {
            assert!(names_this_machine(local), "{local}");
        }
        assert!(!names_this_machine("https://shop.example.com"));
    }

    #[test]
    fn every_state_but_ready_says_what_blocks_an_install() {
        assert_eq!(Readiness::Ready.blocker(), None);
        assert_eq!(Readiness::Off.blocker(), Some(ProblemCode::MarketplaceOff));
        assert_eq!(
            Readiness::NotConnected.blocker(),
            Some(ProblemCode::MarketplaceNotConnected)
        );
        assert_eq!(Readiness::NoKeys.blocker(), Some(ProblemCode::MarketplaceNoKeys));
    }
}
