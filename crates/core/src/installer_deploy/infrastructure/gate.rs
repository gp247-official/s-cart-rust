//! First middleware of the application: a site that is not installed answers every request with one notice, before
//! the store, the session or the cache is looked at.
// @aidlc-unit installer-deploy
// @aidlc-story US-DEP-not-installed-notice
// @aidlc-adr ADR-installer-deploy-not-installed-gate
// @aidlc-story US-security-headers-defaults

use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use laravel::http::{Next, middleware};
use laravel::prelude::*;
use serde_json::json;

use crate::CoreConfig;
use crate::installer_deploy::application::config::InstallConfig;
use crate::security_headers::HeaderPolicy;
use crate::security_headers::infrastructure::middleware::apply;
use crate::system_cli::application::precondition::DATABASE_TIMEOUT;
use crate::system_cli::{InstallProbe, InstallState};

/// The notice for browsers.
const NOTICE: &str = include_str!("not_installed.html");
/// The notice for API clients.
pub const NOTICE_MESSAGE: &str = "This site is not installed yet. Run gp247:install on the server.";
/// Seconds after which a client may ask again.
const RETRY_AFTER: &str = "300";
/// Shortest time between two looks at a database that has no site yet.
const RECHECK: Duration = Duration::from_secs(1);

/// What this process knows about the installation.
#[derive(Debug, Clone, Copy)]
enum Known {
    /// Not asked yet, or the database did not answer.
    Nothing,
    /// No site when last asked; ask again after this moment.
    Missing(Instant),
    /// There is a site; never asked again.
    Installed,
}

/// Memory of [`not_installed_gate`], one per process.
///
/// AI-DLC: unit installer-deploy · story US-DEP-not-installed-notice
pub struct InstallGate(Mutex<Known>);

impl Default for InstallGate {
    fn default() -> Self {
        Self(Mutex::new(Known::Nothing))
    }
}

impl InstallGate {
    /// Whether requests must get the notice now.
    async fn is_closed(&self) -> bool {
        {
            let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            match *known {
                Known::Installed => return false,
                Known::Missing(until) if Instant::now() < until => return true,
                // WHY moved forward before asking: requests arriving meanwhile keep the notice instead of asking too.
                Known::Missing(_) => *known = Known::Missing(Instant::now() + RECHECK),
                Known::Nothing => {}
            }
        }
        let state = laravel::task::timeout(DATABASE_TIMEOUT, InstallProbe::state()).await;
        let (known, closed) = match state {
            Ok(Ok(InstallState::Installed)) => (Known::Installed, false),
            Ok(Ok(_)) => (Known::Missing(Instant::now() + RECHECK), true),
            // WHY let through: a site whose database is down is not a site to install.
            Ok(Err(_)) | Err(_) => (Known::Nothing, false),
        };
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = known;
        closed
    }
}

/// Answers `503` with how to install while the database holds no site; costs nothing once it does.
///
/// AI-DLC: unit installer-deploy · story US-DEP-not-installed-notice
#[middleware]
pub async fn not_installed_gate(request: Request, next: Next) -> laravel::Result<Response> {
    let enabled = laravel::config().section::<InstallConfig>().gate;
    if !enabled || !laravel::resolve::<InstallGate>().await?.is_closed().await {
        return Ok(next.run(request).await);
    }
    let secure = request.is_secure();
    let path = request.path().trim_start_matches('/');
    let api = path == "api" || path.starts_with("api/");
    let response = if api || request.wants_json() {
        let body =
            Json(json!({ "error": 1, "msg": NOTICE_MESSAGE, "code": "not_installed", "message": NOTICE_MESSAGE }));
        (StatusCode::SERVICE_UNAVAILABLE, body).into_response()
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, NOTICE)
            .into_response()
            .with_header("content-type", "text/html; charset=utf-8")
    };
    let mut response = response
        .with_header("retry-after", RETRY_AFTER)
        .with_header("cache-control", "no-store")
        .with_header("x-robots-tag", "noindex, nofollow");
    // WHY here: this gate runs outside the security headers middleware, and there are no saved settings to read yet.
    if laravel::config().section::<CoreConfig>().security_headers {
        apply(&HeaderPolicy::conservative(), response.headers_mut(), secure);
    }
    Ok(response)
}
