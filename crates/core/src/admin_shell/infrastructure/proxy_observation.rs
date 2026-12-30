//! Notices when an administrator comes through a reverse proxy the site was not told about (S-Cart PHP
//! `ProxyTrustObservation`), for the check `trusted_proxies`.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use std::net::IpAddr;
use std::sync::atomic::{AtomicI64, Ordering};

use laravel::cache;
use laravel::config::app::Environment;
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

use super::models::AdminUser;
use crate::admin_shell::application::alert_checks::UNDECLARED_PROXY;
use crate::admin_shell::domain::system_alert::{ProxyTraces, through_undeclared_proxy};
use crate::rbac::application::manage::Actor;

/// Headers in which a CDN names the visitor; the framework leaves them in place.
const CDN_VISITOR: [&str; 2] = ["cf-connecting-ip", "true-client-ip"];
/// Seconds between two observations of a process: the answer hardly ever changes.
const EVERY: i64 = 60;

/// Remembers the proxy, or that it was declared since, from the requests of administrators only: anybody can send such
/// headers. It runs after the authorization and never changes the answer.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
#[middleware]
pub async fn observe_proxy(auth: laravel::auth::Auth<AdminUser>, request: Request, next: Next) -> Response {
    // WHY a process-wide time: it carries nothing about a request, and saves a cache write on each of them.
    static LAST: AtomicI64 = AtomicI64::new(0);
    let now = laravel::now().timestamp().as_second();
    let last = LAST.load(Ordering::Relaxed);
    if (now - last).abs() >= EVERY
        && let Ok(Some(user)) = auth.user().await
        && Actor::of(&user).await.is_ok_and(|actor| actor.administrator)
        && LAST
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        && let Err(error) = remember(&request).await
    {
        tracing::warn!(%error, "the reverse proxy in use was not noted");
    }
    next.run(request).await
}

/// Notes what this request tells.
async fn remember(request: &Request) -> laravel::Result<()> {
    let traces = ProxyTraces {
        forwarded: request.header("x-forwarded-for").is_some(),
        cdn_visitor: CDN_VISITOR
            .iter()
            .find_map(|name| request.header(*name)?.trim().parse::<IpAddr>().ok()),
        real_ip: request.header("x-real-ip").is_some(),
        via: request.header("via").is_some(),
    };
    let production = laravel::config().app.env == Environment::Production;
    if through_undeclared_proxy(request.ip(), traces, production) {
        cache::put(UNDECLARED_PROXY, request.ip().to_string(), 24.hours()).await
    } else if traces.forwarded {
        cache::forget(UNDECLARED_PROXY).await.map(drop)
    } else {
        // WHY nothing: somebody reaching the server directly tells nothing about the proxy everyone else comes through.
        Ok(())
    }
}
