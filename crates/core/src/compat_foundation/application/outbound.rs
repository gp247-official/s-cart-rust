//! The one way GP247 sends mail: [`to`] picks the mailer of the store the mail speaks for — the store's SMTP account
//! (`gp247-smtp`) or the application's default mailer — and the store travels with the mail as a [`MailStore`] option,
//! so the SMTP transport reads that store's account when it sends, also in a queue worker. Sending straight through
//! `laravel::mail` would bypass SMTP; a static guard test forbids it outside this file.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-mail-delivery-hardening
// @aidlc-story US-CMP-queued-mail-store-context
// @aidlc-adr ADR-compat-foundation-mail-store-routing
// @aidlc-story US-compat-foundation-substore-smtp-network-guard
// @aidlc-adr ADR-compat-foundation-substore-smtp-network-guard

use std::collections::HashMap;
use std::fmt;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};

use laravel::http::client::reqwest::Url;
use laravel::mail::{self, PendingMail, Recipients, TransportOption};
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};

use crate::compat_foundation::domain::mail_route::{
    Decision, DefaultReason, HostPolicy, SmtpAccount, addresses_allowed, decide, ip_literal, smtp_host_policy,
};
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::{DomainError, StoreId};

/// Name of the mailer (and driver) that sends over a store's SMTP account.
pub const SMTP_MAILER: &str = "gp247-smtp";
/// Days the last SMTP failure of a store is remembered.
const FAILURE_DAYS: i64 = 7;
/// Longest server answer kept for the administrator.
const REPLY_LIMIT: usize = 200;
/// Longest wait for the name of a store's SMTP server to resolve.
const RESOLVE_SECONDS: i64 = 5;

/// The store a mail speaks for, attached with `Message::with`; it holds the store's id only, never a secret, so a
/// queued mail carries nothing but that id.
///
/// AI-DLC: unit compat-foundation · story US-CMP-queued-mail-store-context
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailStore(String);

impl MailStore {
    /// Option naming `store`.
    pub fn new(store: &StoreId) -> Self {
        Self(store.as_str().to_string())
    }

    /// The store.
    ///
    /// # Errors
    ///
    /// [`DomainError`] when the id does not parse: the mail must not leave over another store's account.
    pub fn store(&self) -> Result<StoreId, DomainError> {
        StoreId::parse(&self.0)
    }
}

impl TransportOption for MailStore {
    const NAME: &'static str = "gp247.store";
}

/// Where a store's mail goes.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Over this SMTP account.
    Smtp(SmtpAccount),
    /// Through the application's default mailer (`MAIL_MAILER`).
    Default(DefaultReason),
}

impl Route {
    /// Name of the mailer that sends it.
    pub fn mailer(&self) -> String {
        match self {
            Self::Smtp(_) => SMTP_MAILER.to_string(),
            Self::Default(_) => laravel::config().mail.default.clone(),
        }
    }
}

/// A route and the store whose settings decided it (the root store for a store that follows it), under which SMTP
/// failures are remembered.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// Where the mail goes.
    pub route: Route,
    /// Store whose settings were used.
    pub owner: StoreId,
}

/// Settings in force for `store`: the GLOBAL rows, overridden by the store's own.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
pub async fn effective_settings(store: &StoreId) -> laravel::Result<HashMap<String, String>> {
    let config = laravel::resolve::<CoreConfigRepository>().await?;
    let mut effective: HashMap<String, String> = (*config.values(&StoreId::global()).await?).clone();
    if !store.is_global() {
        effective.extend(
            config
                .values(store)
                .await?
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
    Ok(effective)
}

/// The decision of `store` from its settings in force and its own rows.
async fn decision_of(store: &StoreId) -> laravel::Result<Decision> {
    let config = laravel::resolve::<CoreConfigRepository>().await?;
    let own = config.values(store).await?;
    Ok(decide(store.is_root(), &effective_settings(store).await?, &own))
}

/// Where the mail of `store` goes now and whose settings decided it (read through the shared, versioned memo). The
/// GLOBAL pseudo-store sends as the root store.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
pub async fn resolve(store: &StoreId) -> laravel::Result<Resolved> {
    let mut owner = if store.is_global() {
        StoreId::root()
    } else {
        store.clone()
    };
    let mut decision = decision_of(&owner).await?;
    if decision == Decision::FollowRoot {
        owner = StoreId::root();
        decision = decision_of(&owner).await?;
    }
    let route = match decision {
        Decision::Smtp(account) => Route::Smtp(account),
        Decision::Default(reason) => Route::Default(reason),
        // WHY: the root store never follows another store; reaching this would be a bug of `decide`.
        Decision::FollowRoot => Route::Default(DefaultReason::SmtpOff),
    };
    Ok(Resolved { route, owner })
}

/// Where the mail of `store` goes now.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
pub async fn route_for(store: &StoreId) -> laravel::Result<Route> {
    Ok(resolve(store).await?.route)
}

/// A mail of `store` to `recipients` on the mailer that store uses, with the route it was given, so a caller that
/// reports where the mail went names the mailer that actually sent it.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
pub async fn routed(store: &StoreId, recipients: impl Recipients) -> laravel::Result<(Route, PendingMail)> {
    let route = route_for(store).await?;
    let pending = mail::to(recipients).mailer(route.mailer());
    Ok((route, pending))
}

/// A mail of `store` to `recipients`, on the mailer that store uses.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
pub async fn to(store: &StoreId, recipients: impl Recipients) -> laravel::Result<PendingMail> {
    Ok(routed(store, recipients).await?.1)
}

/// Whether the SMTP server of an account may be reached, and where.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-substore-smtp-network-guard
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostCheck {
    /// No limit: the root store's settings.
    Unrestricted,
    /// Every address the host names is allowed: connect to these, never to the name again.
    Checked(Vec<IpAddr>),
    /// The host is, or a name resolving to, an address the store may not reach (this machine, an internal network, a
    /// link-local or cloud metadata address).
    Internal,
    /// The name does not resolve now.
    Unresolved,
}

/// Checks the SMTP server `host` of an account owned by `owner` (the store whose settings decided the route): a store
/// other than the root one may only reach public addresses — or, when the site owner allows private relays, anything
/// but link-local and cloud metadata addresses — checked after resolving the name once.
///
/// WHY: the caller connects to the addresses returned, so a name answering a public address here and an internal one a
/// moment later (DNS rebinding) is never resolved again.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-substore-smtp-network-guard
pub async fn vet_smtp_host(owner: &StoreId, host: &str) -> HostCheck {
    let private_allowed = laravel::config().section::<CoreConfig>().smtp_substore_private_network;
    let policy = smtp_host_policy(owner.is_root() || owner.is_global(), private_allowed);
    if policy == HostPolicy::Any {
        return HostCheck::Unrestricted;
    }
    let addresses = match ip_literal(host) {
        Some(address) => vec![address],
        None => match resolve_name(host).await {
            Some(found) if !found.is_empty() => found,
            _ => return HostCheck::Unresolved,
        },
    };
    let allowed = addresses_allowed(policy, &addresses)
        && (policy != HostPolicy::PublicOnly || !is_this_machine(&addresses).await);
    if allowed {
        HostCheck::Checked(addresses)
    } else {
        HostCheck::Internal
    }
}

/// Whether one of `addresses` is this machine under a public address: one of its own network interfaces, or what the
/// site's own host name (`APP_URL`) resolves to.
///
/// WHY: services listening on every interface (a database, a cache, a port published by Docker) answer on the
/// server's public address too, and traffic to it never leaves the machine.
async fn is_this_machine(addresses: &[IpAddr]) -> bool {
    if addresses.iter().any(|address| is_own_address(*address)) {
        return true;
    }
    let site = laravel::config().section::<laravel::config::app::App>().url.clone();
    let Some(host) = Url::parse(&site)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
    else {
        return false;
    };
    let own = match ip_literal(&host) {
        Some(address) => vec![address],
        None => resolve_name(&host).await.unwrap_or_default(),
    };
    addresses.iter().any(|address| own.contains(address))
}

/// Whether `address` belongs to a network interface of this machine: binding a socket to it succeeds only then.
/// Nothing is sent.
fn is_own_address(address: IpAddr) -> bool {
    UdpSocket::bind(SocketAddr::new(address, 0)).is_ok()
}

/// Addresses `host` resolves to, through the system resolver on the framework's blocking pool; `None` when the name
/// does not resolve within [`RESOLVE_SECONDS`].
async fn resolve_name(host: &str) -> Option<Vec<IpAddr>> {
    let name = host.trim().to_string();
    let lookup = laravel::task::spawn_blocking(move || {
        (name.as_str(), 0)
            .to_socket_addrs()
            .map(|found| found.map(|address| address.ip()).collect::<Vec<_>>())
    });
    match laravel::task::timeout(RESOLVE_SECONDS.seconds(), lookup).await {
        Ok(Ok(Ok(found))) => Some(found),
        _ => None,
    }
}

/// A mail the SMTP server did not take. Its text — which job failures and logs keep — names what failed and the reply
/// code only; the server's answer, which often repeats the recipient's address, is kept apart for the administrator
/// who asked for a test mail.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtpDeliveryError {
    /// What failed.
    pub kind: FailureKind,
    /// SMTP reply code, when the server answered.
    pub code: Option<u16>,
    reply: Option<String>,
}

impl SmtpDeliveryError {
    /// Error of `kind`, with the server's `code` and `reply` when it answered as an SMTP server.
    pub fn new(kind: FailureKind, code: Option<u16>, reply: Option<&str>) -> Self {
        let reply = code.and(reply).map(clean_reply).filter(|reply| !reply.is_empty());
        Self { kind, code, reply }
    }

    /// The server's answer (one line, control characters removed, at most 200 characters), when it gave one.
    pub fn reply(&self) -> Option<&str> {
        self.reply.as_deref()
    }
}

impl fmt::Display for SmtpDeliveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "SMTP {}", self.kind.as_str())?;
        match self.code {
            Some(code) => write!(formatter, " ({code})"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for SmtpDeliveryError {}

/// `reply` on one line, without control characters, cut at [`REPLY_LIMIT`] characters.
fn clean_reply(reply: &str) -> String {
    let flat: String = reply
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();
    flat.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(REPLY_LIMIT)
        .collect()
}

/// What went wrong the last time a store's mail went over SMTP.
///
/// AI-DLC: unit compat-foundation · story US-admin-shell-mail-delivery-warning
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// The server could not be reached.
    Connect,
    /// Encryption could not be set up (no STARTTLS, bad certificate).
    Tls,
    /// The account was refused.
    Auth,
    /// The server refused the mail for good.
    Refused,
    /// The server asked to try again later.
    Temporary,
    /// The server is on this machine or an internal network, which the store may not reach: nothing was sent.
    Blocked,
    /// Anything else.
    Other,
}

impl FailureKind {
    /// Key of the kind, as the admin and `doctor` name it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Tls => "tls",
            Self::Auth => "auth",
            Self::Refused => "refused",
            Self::Temporary => "temporary",
            Self::Blocked => "blocked",
            Self::Other => "other",
        }
    }
}

/// The last SMTP failure of a store: when, what, and the server's three-digit code (never its full answer, which may
/// name the recipient).
///
/// AI-DLC: unit compat-foundation · story US-admin-shell-mail-delivery-warning
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmtpFailure {
    /// Unix time, in seconds.
    pub at: i64,
    /// What went wrong.
    pub kind: FailureKind,
    /// SMTP reply code, when the server answered.
    pub code: Option<u16>,
}

fn failure_key(store: &StoreId) -> String {
    format!("gp247:mail:smtp-failure:{store}")
}

/// Remembers that sending a mail of `store` over SMTP failed; a broken cache is logged, never raised over the
/// delivery error.
///
/// AI-DLC: unit compat-foundation · story US-admin-shell-mail-delivery-warning
pub async fn record_failure(store: &StoreId, kind: FailureKind, code: Option<u16>) {
    let failure = SmtpFailure {
        at: laravel::now().timestamp().as_second(),
        kind,
        code,
    };
    if let Err(error) = laravel::cache::put(&failure_key(store), failure, FAILURE_DAYS.days()).await {
        tracing::warn!(store = %store, %error, "could not remember the SMTP failure");
    }
}

/// Forgets the last SMTP failure of `store` after a mail went through.
///
/// AI-DLC: unit compat-foundation · story US-admin-shell-mail-delivery-warning
pub async fn clear_failure(store: &StoreId) {
    if let Err(error) = laravel::cache::forget(&failure_key(store)).await {
        tracing::warn!(store = %store, %error, "could not forget the SMTP failure");
    }
}

/// The last SMTP failure of `store` within the last week.
///
/// # Errors
///
/// Cache failures.
///
/// AI-DLC: unit compat-foundation · story US-admin-shell-mail-delivery-warning
pub async fn last_failure(store: &StoreId) -> laravel::Result<Option<SmtpFailure>> {
    laravel::cache::get::<SmtpFailure>(&failure_key(store)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_option_holds_the_id_only_and_refuses_a_broken_id() {
        let store = StoreId::parse("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V").expect("store id");
        let option = MailStore::new(&store);
        assert_eq!(serde_json::to_string(&option).expect("json"), format!("\"{store}\""));
        assert_eq!(option.store().expect("store"), store);
        assert!(MailStore("not a store id".into()).store().is_err());
        assert_eq!(MailStore::NAME, "gp247.store");
    }

    #[test]
    fn a_delivery_error_names_the_failure_and_keeps_the_answer_apart() {
        let error = SmtpDeliveryError::new(
            FailureKind::Refused,
            Some(550),
            Some("5.1.1 <ana@example.test>:\r\n no such user"),
        );
        assert_eq!(error.to_string(), "SMTP refused (550)");
        assert_eq!(error.reply(), Some("5.1.1 <ana@example.test>: no such user"));
        let banner = SmtpDeliveryError::new(FailureKind::Connect, None, Some("SSH-2.0-OpenSSH_9.6"));
        assert_eq!((banner.to_string().as_str(), banner.reply()), ("SMTP connect", None));
        let long = SmtpDeliveryError::new(FailureKind::Temporary, Some(451), Some(&"x".repeat(500)));
        assert_eq!(long.reply().map(str::len), Some(REPLY_LIMIT));
    }

    #[test]
    fn an_address_of_this_machine_is_recognised_without_sending_anything() {
        assert!(is_own_address("127.0.0.1".parse().expect("ip")));
        assert!(!is_own_address("8.8.8.8".parse().expect("ip")));
        assert!(!is_own_address("203.0.113.9".parse().expect("ip")));
    }

    #[test]
    fn failure_kinds_have_stable_keys() {
        let kinds = [
            FailureKind::Connect,
            FailureKind::Tls,
            FailureKind::Auth,
            FailureKind::Refused,
            FailureKind::Temporary,
            FailureKind::Blocked,
            FailureKind::Other,
        ];
        for kind in kinds {
            let json = serde_json::to_string(&kind).expect("json");
            assert_eq!(json, format!("\"{}\"", kind.as_str()));
        }
    }
}
