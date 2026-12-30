//! Test application of the security headers: the core plus a provider with probe routes (a JSON answer, a download, a
//! page that sets its own frame header) and an extension that keeps location usable.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults

use gp247_core::admin_shell::AdminUser;
use gp247_core::security_headers::application::settings::{SettingsInput, save};
use gp247_core::security_headers::{BrowserFeature, security_header_grants};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::http::Response;
use laravel::prelude::{Json, Redirect};
use laravel::testing::prelude::*;
use laravel::view::Html;
use serde_json::json;

/// Admin path of the screen.
pub const SCREEN: &str = "/gp247_admin/security_headers";
/// A page.
pub const PAGE: &str = "/__sh/page";
/// A JSON answer.
pub const JSON: &str = "/__sh/json";
/// A download.
pub const DOWNLOAD: &str = "/__sh/download";
/// A page that sets `X-Frame-Options: DENY` itself.
pub const FRAMED: &str = "/__sh/framed";
/// A redirect.
pub const REDIRECT: &str = "/__sh/redirect";
/// An API answer.
pub const API: &str = "/api/__sh/ping";
/// Address of the trusted reverse proxy of [`behind_proxy`].
pub const PROXY: [u8; 4] = [10, 0, 0, 1];
/// Name of the extension that keeps location usable.
pub const LOCATOR: &str = "store-locator";

/// Probe routes and a location grant, as an extension crate would declare it.
pub struct ProbeProvider;

impl ServiceProvider for ProbeProvider {
    /// Keeps location usable on behalf of the store locator.
    fn config(&self, config: &mut Config, _env: &Env) {
        security_header_grants(config).allow(BrowserFeature::Geolocation, LOCATOR);
    }

    /// Mounts the probe routes.
    fn register(&self, app: &mut Registrar) {
        app.routing().web(|route| {
            route.get(PAGE, async || Html::raw("<p>page</p>"));
            route.get(JSON, async || Json(json!({ "ok": true })));
            route.get(DOWNLOAD, async || {
                Response::new("a,b\n")
                    .with_header("content-type", "text/csv")
                    .with_header("content-disposition", "attachment; filename=export.csv")
            });
            route.get(FRAMED, async || {
                Response::new(Html::raw("<p>framed</p>")).with_header("x-frame-options", "DENY")
            });
            route.get(REDIRECT, async || Redirect::to(PAGE));
        });
        app.routing().api(|route| {
            route.get("/__sh/ping", async || Json(json!({ "pong": true })));
        });
    }
}

/// The core and the probe provider.
pub fn configure() -> ApplicationBuilder {
    super::configure().with_providers(|providers| {
        providers.add(ProbeProvider);
    })
}

/// Default test application (site address `http://localhost`).
pub fn create() -> Application {
    configure().create()
}

/// Application on `https://localhost` behind the reverse proxy at [`PROXY`].
pub fn behind_proxy() -> Application {
    configure()
        .with_env("APP_URL", "https://localhost")
        .with_env("GP247_TRUSTED_PROXIES", "10.0.0.1")
        .create()
}

/// Application whose operator set the emergency switch.
pub fn emergency_off() -> Application {
    configure().with_env("GP247_SECURITY_HEADERS", "0").create()
}

/// An administrator holding the `administrator` role (rolled back with the test).
pub async fn administrator(username: &str) -> AdminUser {
    let admin = super::staff(username).await;
    super::grant_role(&admin, "administrator").await;
    admin
}

/// Settings with the four headers as given and HSTS off.
pub fn headers(frame: bool, nosniff: bool, referrer: bool, permissions: bool) -> SettingsInput {
    SettingsInput {
        frame,
        nosniff,
        referrer,
        permissions,
        hsts_enabled: false,
        hsts_max_age: 300,
        hsts_subdomains: false,
        hsts_preload: false,
    }
}

/// Saves `input` through the service, as the screen does; panics on a refused rule.
pub async fn store(input: SettingsInput) {
    save(&input)
        .await
        .expect("settings written")
        .expect("settings accepted");
}

/// Every value of `name` on a response.
pub fn values(response: &laravel::testing::TestResponse, name: &str) -> Vec<String> {
    response
        .headers()
        .get_all(name)
        .iter()
        .map(|v| v.to_str().unwrap_or_default().to_owned())
        .collect()
}
