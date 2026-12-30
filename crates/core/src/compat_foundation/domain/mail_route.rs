//! Which stores send their mail over SMTP, and how: the rules of S-Cart PHP `CoreServiceProvider::bootDefault` and
//! `GP247\Core\Mail\SmtpTransport`, with the decisions of the Rust edition (store-of-its-own SMTP, TLS that never sends a
//! password in clear, the app's own sender address when no SMTP sender is set). Pure: callers pass the settings in.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-mail-delivery-hardening
// @aidlc-adr ADR-compat-foundation-mail-store-routing
// @aidlc-adr ADR-compat-foundation-smtp-transport
// @aidlc-story US-compat-foundation-substore-smtp-network-guard
// @aidlc-adr ADR-compat-foundation-substore-smtp-network-guard

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;

use crate::kernel::network::{is_internal, is_metadata_or_link_local};

/// Setting turning SMTP on for the root store (GLOBAL row, code `env_mail`).
pub const SMTP_MODE: &str = "smtp_mode";
/// SMTP host of a store.
pub const SMTP_HOST: &str = "smtp_host";
/// SMTP port of a store.
pub const SMTP_PORT: &str = "smtp_port";
/// `ssl`, `tls` or blank.
pub const SMTP_SECURITY: &str = "smtp_security";
/// SMTP account name.
pub const SMTP_USER: &str = "smtp_user";
/// SMTP account password (secret).
pub const SMTP_PASSWORD: &str = "smtp_password";
/// Name shown as the sender.
pub const SMTP_NAME: &str = "smtp_name";
/// Address mail is sent from.
pub const SMTP_FROM: &str = "smtp_from";

/// Port of a TLS connection opened before any SMTP command (S-Cart PHP `smtps`).
pub const SUBMISSIONS_PORT: u16 = 465;
/// Port of message submission (S-Cart PHP `smtp`).
pub const SUBMISSION_PORT: u16 = 587;

/// How the connection to the SMTP server is encrypted.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsMode {
    /// TLS from the first byte (`smtp_security = ssl`).
    Wrapper,
    /// STARTTLS, and no mail at all when the server does not offer it.
    Required,
    /// STARTTLS when the server offers it, plain otherwise.
    Opportunistic,
    /// No encryption: a relay on this machine (the traffic never leaves it).
    Plain,
}

impl TlsMode {
    /// Mode for `security` as saved (`ssl`, `tls`, anything else), for an account named `user` on `host`.
    ///
    /// WHY: S-Cart PHP sends anything but `ssl` as plain `smtp` with opportunistic STARTTLS, which also sends the
    /// password in clear to a server that offers no TLS. Here an account always needs encryption, `tls` means what it
    /// says, and a relay on the same machine (postfix on loopback) is spoken to in plain: its STARTTLS usually offers a
    /// self-signed certificate, which a verified handshake would refuse, and the traffic never leaves the machine.
    pub fn for_account(security: &str, user: &str, host: &str) -> Self {
        match security {
            "ssl" => Self::Wrapper,
            "tls" => Self::Required,
            _ if is_loopback(host) => Self::Plain,
            _ if !user.is_empty() => Self::Required,
            _ => Self::Opportunistic,
        }
    }

    /// Port used when none is saved.
    pub const fn default_port(self) -> u16 {
        match self {
            Self::Wrapper => SUBMISSIONS_PORT,
            Self::Required | Self::Opportunistic | Self::Plain => SUBMISSION_PORT,
        }
    }
}

/// Whether `host` is this machine (`localhost`, `127.0.0.0/8`, `::1`).
pub fn is_loopback(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The address `host` names when it is written as an IP address (brackets allowed), else `None`: a name to resolve.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-substore-smtp-network-guard
pub fn ip_literal(host: &str) -> Option<IpAddr> {
    host.trim().trim_start_matches('[').trim_end_matches(']').parse().ok()
}

/// How far the SMTP server of an account owned by a store may reach.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-substore-smtp-network-guard
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostPolicy {
    /// Anywhere: the root store's settings, which are the site owner's own.
    Any,
    /// Anywhere but link-local and cloud metadata addresses: a store, on a site whose owner allows private relays.
    NoMetadata,
    /// Public addresses only: a store.
    PublicOnly,
}

/// The policy of the SMTP server of an account owned by a store.
///
/// WHY: the root store's settings are the site owner's own (a relay on this machine or the LAN is a normal setup); a
/// store's own settings come from whoever manages that store, who must not reach the site's own network (SSRF). An
/// owner allowing private relays still never needs link-local or metadata addresses, which hand out credentials.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-substore-smtp-network-guard
pub const fn smtp_host_policy(owner_is_root: bool, private_network_allowed: bool) -> HostPolicy {
    match (owner_is_root, private_network_allowed) {
        (true, _) => HostPolicy::Any,
        (false, true) => HostPolicy::NoMetadata,
        (false, false) => HostPolicy::PublicOnly,
    }
}

/// Whether an SMTP server whose host names `addresses` may be reached under `policy`: at least one address and each of
/// them allowed — a name that also resolves to a refused address is refused whole.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-substore-smtp-network-guard
pub fn addresses_allowed(policy: HostPolicy, addresses: &[IpAddr]) -> bool {
    let refused = |address: &IpAddr| match policy {
        HostPolicy::Any => false,
        HostPolicy::NoMetadata => is_metadata_or_link_local(*address),
        HostPolicy::PublicOnly => is_internal(*address),
    };
    policy == HostPolicy::Any || (!addresses.is_empty() && !addresses.iter().any(refused))
}

/// The SMTP account a store sends with.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
#[derive(Clone, PartialEq, Eq)]
pub struct SmtpAccount {
    /// Host name or address.
    pub host: String,
    /// Port (the saved one, else the default of the TLS mode).
    pub port: u16,
    /// Encryption of the connection.
    pub tls: TlsMode,
    /// Account name; blank sends no `AUTH`.
    pub user: String,
    /// Account password.
    pub password: String,
    /// Address to send from; blank keeps the sender of the message.
    pub from: String,
    /// Name to send under; blank keeps the name of the message.
    pub name: String,
}

impl fmt::Debug for SmtpAccount {
    /// Never prints the password.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SmtpAccount")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("user", &self.user)
            .field("password", &if self.password.is_empty() { "" } else { "<redacted>" })
            .field("from", &self.from)
            .field("name", &self.name)
            .finish()
    }
}

impl SmtpAccount {
    /// The account described by `values` (settings in force for a store), or `None` without a host.
    pub fn from_settings(values: &HashMap<String, String>) -> Option<Self> {
        let host = text(values, SMTP_HOST).trim().to_string();
        if host.is_empty() {
            return None;
        }
        let user = text(values, SMTP_USER).to_string();
        let tls = TlsMode::for_account(text(values, SMTP_SECURITY).trim(), &user, &host);
        let port = text(values, SMTP_PORT)
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
            .unwrap_or_else(|| tls.default_port());
        Some(Self {
            host,
            port,
            tls,
            user,
            password: text(values, SMTP_PASSWORD).to_string(),
            from: text(values, SMTP_FROM).trim().to_string(),
            name: text(values, SMTP_NAME).trim().to_string(),
        })
    }

    /// Sender of a message that would go from `name <address>`: the account's own address when it has one, under its
    /// own name, else the message's name; `None` keeps the message's sender.
    pub fn sender(&self, name: &str) -> Option<(String, String)> {
        if self.from.is_empty() {
            return None;
        }
        let name = if self.name.is_empty() { name } else { self.name.as_str() };
        Some((self.from.clone(), name.to_string()))
    }
}

/// Why a store's mail goes through the default mailer of the application.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultReason {
    /// SMTP is off.
    SmtpOff,
    /// SMTP is on but no host is saved.
    HostMissing,
}

/// What a store does with its mail, before the root store's choice is known.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Send with this account.
    Smtp(SmtpAccount),
    /// Send through the application's default mailer.
    Default(DefaultReason),
    /// A store without an SMTP host of its own does what the root store does.
    FollowRoot,
}

/// The decision of a store: `effective` are its settings in force (GLOBAL overridden by its own rows), `own` its own
/// rows only.
///
/// WHY: S-Cart PHP sends a sub-store over SMTP whenever its (inherited) host is set, even with SMTP off for the root;
/// the Rust edition keeps "a store with SMTP of its own uses it" and lets the others follow the root store.
pub fn decide(is_root: bool, effective: &HashMap<String, String>, own: &HashMap<String, String>) -> Decision {
    if !is_root {
        return if text(own, SMTP_HOST).trim().is_empty() {
            Decision::FollowRoot
        } else {
            SmtpAccount::from_settings(effective).map_or(Decision::Default(DefaultReason::HostMissing), Decision::Smtp)
        };
    }
    if !is_on(effective, SMTP_MODE) {
        return Decision::Default(DefaultReason::SmtpOff);
    }
    SmtpAccount::from_settings(effective).map_or(Decision::Default(DefaultReason::HostMissing), Decision::Smtp)
}

/// Whether switch `key` is on: saved and neither blank nor `0` (as S-Cart PHP reads switches).
pub fn is_on(values: &HashMap<String, String>, key: &str) -> bool {
    values.get(key).is_some_and(|value| !matches!(value.trim(), "" | "0"))
}

fn text<'a>(values: &'a HashMap<String, String>, key: &str) -> &'a str {
    values.get(key).map_or("", String::as_str)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn object(value: &Value) -> HashMap<String, String> {
        value
            .as_object()
            .expect("object")
            .iter()
            .map(|(key, value)| (key.clone(), value.as_str().expect("text").to_string()))
            .collect()
    }

    const VECTORS: &str = include_str!("../../../tests/vectors/compat-foundation_mail-route.json");

    #[test]
    fn store_decisions_follow_the_shared_vectors() {
        let vectors: Value = serde_json::from_str(VECTORS).expect("vectors");
        for case in vectors["decide"].as_array().expect("decide") {
            let decision = decide(
                case["root"].as_bool().expect("root"),
                &object(&case["effective"]),
                &object(&case["own"]),
            );
            let kind = match decision {
                Decision::Smtp(_) => "smtp",
                Decision::Default(DefaultReason::SmtpOff) => "smtp_off",
                Decision::Default(DefaultReason::HostMissing) => "host_missing",
                Decision::FollowRoot => "follow_root",
            };
            assert_eq!(kind, case["expect"], "{}", case["name"]);
        }
    }

    #[test]
    fn tls_modes_and_ports_follow_the_shared_vectors() {
        let vectors: Value = serde_json::from_str(VECTORS).expect("vectors");
        for case in vectors["tls"].as_array().expect("tls") {
            let text = |key: &str| case[key].as_str().expect(key);
            let mode = TlsMode::for_account(text("security"), text("user"), text("host"));
            let expected = match text("mode") {
                "wrapper" => TlsMode::Wrapper,
                "required" => TlsMode::Required,
                "plain" => TlsMode::Plain,
                _ => TlsMode::Opportunistic,
            };
            assert_eq!(mode, expected, "{case}");
            assert_eq!(
                u64::from(mode.default_port()),
                case["port"].as_u64().expect("port"),
                "{case}"
            );
        }
    }

    #[test]
    fn an_account_reads_its_port_and_falls_back_to_the_default() {
        let saved = SmtpAccount::from_settings(&map(&[("smtp_host", " smtp.example.com "), ("smtp_port", "2525")]))
            .expect("account");
        assert_eq!((saved.host.as_str(), saved.port), ("smtp.example.com", 2525));
        for port in ["", "0", "70000", "abc"] {
            let account = SmtpAccount::from_settings(&map(&[
                ("smtp_host", "h"),
                ("smtp_security", "ssl"),
                ("smtp_port", port),
            ]))
            .expect("account");
            assert_eq!(account.port, SUBMISSIONS_PORT, "port {port:?}");
        }
        assert!(SmtpAccount::from_settings(&map(&[("smtp_host", "  ")])).is_none());
    }

    #[test]
    fn a_store_with_smtp_of_its_own_sends_with_its_account_and_the_inherited_rest() {
        let effective = map(&[
            ("smtp_host", "mail.shop-b.example"),
            ("smtp_user", "shop-b"),
            ("smtp_password", "pw"),
            ("smtp_port", "465"),
            ("smtp_security", "ssl"),
        ]);
        let own = map(&[("smtp_host", "mail.shop-b.example"), ("smtp_user", "shop-b")]);
        let Decision::Smtp(account) = decide(false, &effective, &own) else {
            panic!("expected SMTP");
        };
        assert_eq!(
            (account.user.as_str(), account.port, account.tls),
            ("shop-b", 465, TlsMode::Wrapper)
        );
    }

    #[test]
    fn the_sender_is_the_smtp_address_when_one_is_saved() {
        let mut account = SmtpAccount::from_settings(&map(&[("smtp_host", "h")])).expect("account");
        assert_eq!(account.sender("Shop A"), None);
        account.from = "noreply@shop-a.example".into();
        assert_eq!(
            account.sender("Shop A"),
            Some(("noreply@shop-a.example".into(), "Shop A".into()))
        );
        account.name = "Shop A Orders".into();
        assert_eq!(
            account.sender("Shop A"),
            Some(("noreply@shop-a.example".into(), "Shop A Orders".into()))
        );
    }

    #[test]
    fn the_password_never_appears_in_debug_output() {
        let account =
            SmtpAccount::from_settings(&map(&[("smtp_host", "h"), ("smtp_password", "s3cr3t-pw")])).expect("account");
        let printed = format!("{account:?}");
        assert!(
            !printed.contains("s3cr3t-pw") && printed.contains("<redacted>"),
            "{printed}"
        );
    }

    #[test]
    fn only_a_store_other_than_the_root_one_is_limited_and_never_to_metadata() {
        assert_eq!(smtp_host_policy(true, false), HostPolicy::Any);
        assert_eq!(smtp_host_policy(true, true), HostPolicy::Any);
        assert_eq!(smtp_host_policy(false, true), HostPolicy::NoMetadata);
        assert_eq!(smtp_host_policy(false, false), HostPolicy::PublicOnly);
    }

    #[test]
    fn addresses_are_allowed_only_when_every_one_is() {
        let ip = |text: &str| text.parse::<IpAddr>().expect("address");
        let public = HostPolicy::PublicOnly;
        assert!(addresses_allowed(public, &[ip("8.8.8.8")]));
        assert!(addresses_allowed(public, &[ip("8.8.8.8"), ip("2606:4700:4700::1111")]));
        assert!(!addresses_allowed(public, &[]));
        assert!(!addresses_allowed(public, &[ip("8.8.8.8"), ip("10.0.0.1")]));
        assert!(!addresses_allowed(public, &[ip("::ffff:127.0.0.1")]));
        let private = HostPolicy::NoMetadata;
        assert!(addresses_allowed(private, &[ip("10.0.0.1"), ip("127.0.0.1")]));
        assert!(!addresses_allowed(private, &[ip("10.0.0.1"), ip("169.254.169.254")]));
        assert!(!addresses_allowed(private, &[ip("fe80::1")]));
        assert!(!addresses_allowed(private, &[]));
        assert!(addresses_allowed(HostPolicy::Any, &[ip("169.254.169.254")]));
        assert!(addresses_allowed(HostPolicy::Any, &[]));
    }

    #[test]
    fn an_ip_literal_is_read_with_or_without_brackets() {
        assert_eq!(ip_literal(" 10.0.0.1 "), Some("10.0.0.1".parse().expect("ip")));
        assert_eq!(ip_literal("[::1]"), Some("::1".parse().expect("ip")));
        assert_eq!(ip_literal("fd00::1"), Some("fd00::1".parse().expect("ip")));
        assert_eq!(ip_literal("smtp.example.com"), None);
        assert_eq!(ip_literal("localhost"), None);
    }

    #[test]
    fn loopback_hosts_are_recognised() {
        for host in ["localhost", "LOCALHOST", "127.0.0.1", "127.1.2.3", "::1", "[::1]"] {
            assert!(is_loopback(host), "{host}");
        }
        for host in ["smtp.example.com", "10.0.0.1", "localhost.example.com", ""] {
            assert!(!is_loopback(host), "{host}");
        }
    }
}
