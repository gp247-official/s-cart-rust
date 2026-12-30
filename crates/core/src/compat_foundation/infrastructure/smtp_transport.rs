//! The `gp247-smtp` mail transport: a custom transport of the framework (`laravel::mail::Transport`) that sends the MIME
//! the framework built (`Email::to_mime`) over the SMTP account of the store the mail speaks for, with `lettre` for the
//! SMTP session only. The account is read when the mail is sent, so a worker never keeps an old one.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-mail-delivery-hardening
// @aidlc-story US-CMP-worker-runtime-refresh
// @aidlc-adr ADR-compat-foundation-smtp-transport
// @aidlc-adr ADR-compat-foundation-mail-store-routing
// @aidlc-story US-compat-foundation-substore-smtp-network-guard
// @aidlc-adr ADR-compat-foundation-substore-smtp-network-guard

use std::borrow::Cow;
use std::error::Error as _;
use std::net::IpAddr;
use std::time::Duration;

use laravel::mail::{Address, Email, SentMessage, Transport};
use laravel::time::ToSpan;
use lettre::address::Envelope;
use lettre::transport::smtp::Error as SmtpError;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as MimeAddress;

use crate::compat_foundation::application::outbound::{
    self, FailureKind, HostCheck, MailStore, Route, SmtpDeliveryError,
};
use crate::compat_foundation::domain::mail_route::{SmtpAccount, TlsMode};
use crate::kernel::StoreId;

/// Longest wait for the server, per connection and per command.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Longest whole session: a server answering a byte at a time must not hold a worker or a request for ever.
const SESSION_SECONDS: i64 = 60;
/// SMTP replies that mean the account was refused.
const AUTH_CODES: [u16; 4] = [530, 534, 535, 538];

/// Sends a store's mail over its SMTP account.
///
/// AI-DLC: unit compat-foundation · story US-CMP-mail-delivery-hardening
#[derive(Debug, Clone, Copy, Default)]
pub struct SmtpTransport;

impl Transport for SmtpTransport {
    async fn send(&self, email: &Email) -> laravel::Result<SentMessage> {
        let store = store_of(email)?;
        let resolved = outbound::resolve(&store).await?;
        let owner = resolved.owner;
        let Route::Smtp(account) = resolved.route else {
            // WHY: a queued mail keeps the mailer chosen when it was queued (only the administrator's password reset is
            // queued); SMTP was turned off since, and the framework retries on the same mailer, so the mail is lost
            // once its attempts run out. Recorded so the Email & SMTP tab shows it.
            outbound::record_failure(&owner, FailureKind::Other, None).await;
            tracing::warn!(store = %owner, "a queued mail of a store that no longer sends over SMTP was dropped");
            return Err(failed(SmtpDeliveryError::new(FailureKind::Other, None, None)));
        };
        let mime = email.to_mime().await?;
        let (sender, mime) = match account.sender(email.from().name().unwrap_or_default()) {
            Some((address, name)) => {
                let rewritten = rewrite_from(&mime, &address, &name)?;
                (address, rewritten)
            }
            None => (email.from().email().to_string(), mime),
        };
        let Some(envelope) = envelope(&sender, email) else {
            outbound::record_failure(&owner, FailureKind::Refused, None).await;
            tracing::warn!(store = %owner, "an address of the mail cannot be sent over SMTP");
            return Err(failed(SmtpDeliveryError::new(FailureKind::Refused, None, None)));
        };
        let check = outbound::vet_smtp_host(&owner, &account.host).await;
        if let Some(kind) = refusal(&check) {
            outbound::record_failure(&owner, kind, None).await;
            tracing::warn!(store = %owner, kind = kind.as_str(), "the SMTP server of a store may not be reached; nothing was sent");
            return Err(failed(SmtpDeliveryError::new(kind, None, None)));
        }
        let servers = connect_targets(&account.host, &check);
        let session = deliver_to_any(&account, &servers, &envelope, &mime);
        let outcome = match laravel::task::timeout(SESSION_SECONDS.seconds(), session).await {
            Ok(sent) => sent,
            Err(_) => Err(SmtpDeliveryError::new(FailureKind::Connect, None, None)),
        };
        match outcome {
            Ok(()) => {
                outbound::clear_failure(&owner).await;
                Ok(SentMessage::default())
            }
            Err(error) => {
                outbound::record_failure(&owner, error.kind, error.code).await;
                tracing::warn!(store = %owner, kind = error.kind.as_str(), code = ?error.code, "SMTP delivery failed");
                Err(failed(error))
            }
        }
    }
}

/// The store `email` speaks for: the root store when it names none (the framework's own mailables), an error when the
/// id it names does not parse, so it never leaves over another store's account.
fn store_of(email: &Email) -> laravel::Result<StoreId> {
    match email.option::<MailStore>()? {
        None => Ok(StoreId::root()),
        Some(option) => option.store().map_err(|_| {
            tracing::warn!("a mail names a store id that does not parse");
            failed(SmtpDeliveryError::new(FailureKind::Other, None, None))
        }),
    }
}

/// Why the SMTP server may not be reached at all: an internal address (`blocked`), or a name that does not resolve.
fn refusal(check: &HostCheck) -> Option<FailureKind> {
    match check {
        HostCheck::Internal => Some(FailureKind::Blocked),
        HostCheck::Unresolved => Some(FailureKind::Connect),
        HostCheck::Unrestricted | HostCheck::Checked(_) => None,
    }
}

/// What `lettre` connects to: the host name for an unlimited store (lettre resolves it), else the checked addresses —
/// never the name, so it is not resolved a second time.
fn connect_targets(host: &str, check: &HostCheck) -> Vec<String> {
    match check {
        HostCheck::Unrestricted => vec![host.to_string()],
        HostCheck::Checked(addresses) => addresses.iter().map(ToString::to_string).collect(),
        HostCheck::Internal | HostCheck::Unresolved => Vec::new(),
    }
}

/// Name the server's certificate is checked against (and sent as SNI): the host as typed, without the brackets of an
/// IPv6 address — never the checked address the connection goes to.
fn tls_domain(host: &str) -> String {
    host.trim().trim_start_matches('[').trim_end_matches(']').to_string()
}

/// Sends `mime` over `account` to the first of `servers` that can be reached: the account's host name when the store
/// is not limited, else the checked addresses — the next one is tried only when the previous could not be reached.
async fn deliver_to_any(
    account: &SmtpAccount,
    servers: &[String],
    envelope: &Envelope,
    mime: &[u8],
) -> Result<(), SmtpDeliveryError> {
    let mut last = SmtpDeliveryError::new(FailureKind::Connect, None, None);
    for server in servers {
        match deliver(account, server, envelope, mime).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                last = classify(&error);
                if last.kind != FailureKind::Connect {
                    break;
                }
            }
        }
    }
    Err(last)
}

/// Sends `mime` to the envelope's recipients over `account`, one connection per mail, connecting to `server` (the
/// account's host or an address checked for it) while TLS checks the certificate against the account's host name.
async fn deliver(account: &SmtpAccount, server: &str, envelope: &Envelope, mime: &[u8]) -> Result<(), SmtpError> {
    let tls = match account.tls {
        TlsMode::Wrapper => Tls::Wrapper(TlsParameters::new_rustls(tls_domain(&account.host))?),
        TlsMode::Required => Tls::Required(TlsParameters::new_rustls(tls_domain(&account.host))?),
        TlsMode::Opportunistic => Tls::Opportunistic(TlsParameters::new_rustls(tls_domain(&account.host))?),
        TlsMode::Plain => Tls::None,
    };
    let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(server)
        .port(account.port)
        .tls(tls)
        .timeout(Some(TIMEOUT))
        .hello_name(hello_name());
    if !account.user.is_empty() {
        builder = builder.credentials(Credentials::new(account.user.clone(), account.password.clone()));
    }
    builder.build().send_raw(envelope, mime).await.map(|_| ())
}

/// Name the client greets the server with: the host of `APP_URL`, never the machine's own name.
fn hello_name() -> ClientId {
    let url = laravel::config().section::<laravel::config::app::App>().url.clone();
    client_id(&host_of(&url).unwrap_or_else(|| "localhost".to_string()))
}

/// Greeting of `host`: an address literal for an IP (RFC 5321 refuses a bare address), else the domain.
fn client_id(host: &str) -> ClientId {
    match host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => ClientId::Ipv4(address),
        Ok(IpAddr::V6(address)) => ClientId::Ipv6(address),
        Err(_) => ClientId::Domain(host.to_string()),
    }
}

/// Host part of `url` (`https://shop.example:8443/x` ⇒ `shop.example`).
fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = if host.starts_with('[') {
        host.split_inclusive(']').next().unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default()
    };
    (!host.is_empty()).then(|| host.to_string())
}

/// SMTP envelope: from `sender` to every `To`, `Cc` and `Bcc` address (the MIME has no `Bcc` header); `None` when an
/// address cannot be sent over SMTP.
fn envelope(sender: &str, email: &Email) -> Option<Envelope> {
    let mut recipients: Vec<lettre::Address> = Vec::new();
    for address in email
        .to()
        .iter()
        .chain(email.cc())
        .chain(email.bcc())
        .map(Address::email)
    {
        let address = address.parse::<lettre::Address>().ok()?;
        if !recipients.contains(&address) {
            recipients.push(address);
        }
    }
    Envelope::new(Some(sender.parse().ok()?), recipients).ok()
}

/// `mime` with its `From:` header replaced by `name <address>` (header lines folded below it included); nothing past
/// the end of the header block is touched.
///
/// # Errors
///
/// The message has no `From:` header, or the new header cannot be written.
pub fn rewrite_from(mime: &[u8], address: &str, name: &str) -> laravel::Result<Vec<u8>> {
    let header = from_header(address, name)?;
    let Some((start, end)) = header_span(mime, b"from") else {
        return Err(laravel::Error::msg("the message has no From header"));
    };
    let mut rewritten = Vec::with_capacity(mime.len() + header.len());
    rewritten.extend_from_slice(&mime[..start]);
    rewritten.extend_from_slice(&header);
    rewritten.extend_from_slice(&mime[end..]);
    Ok(rewritten)
}

/// The `From:` header of `name <address>`, encoded as the framework encodes its own (RFC 2047 for non-ASCII names).
fn from_header(address: &str, name: &str) -> laravel::Result<Vec<u8>> {
    let name = (!name.is_empty()).then_some(Cow::Borrowed(name));
    let sample = MessageBuilder::new()
        .from(MimeAddress::new_address(name, address))
        .text_body("")
        .write_to_vec()
        .map_err(|error| laravel::Error::new(500, error))?;
    let (start, end) =
        header_span(&sample, b"from").ok_or_else(|| laravel::Error::msg("could not write the From header"))?;
    Ok(sample[start..end].to_vec())
}

/// Byte range of the header `name` (lowercase) in the header block of `mime`, with its folded lines and final CRLF.
fn header_span(mime: &[u8], name: &[u8]) -> Option<(usize, usize)> {
    let block_end = find(mime, b"\r\n\r\n").map_or(mime.len(), |at| at + 2);
    let mut line_start = 0;
    let mut found: Option<usize> = None;
    while line_start < block_end {
        let line_end = find(&mime[line_start..block_end], b"\r\n").map_or(block_end, |at| line_start + at + 2);
        let line = &mime[line_start..line_end];
        let folded = line.first().is_some_and(|byte| *byte == b' ' || *byte == b'\t');
        match found {
            Some(start) if !folded => return Some((start, line_start)),
            None if is_header(line, name) => found = Some(line_start),
            _ => {}
        }
        line_start = line_end;
    }
    found.map(|start| (start, block_end))
}

fn is_header(line: &[u8], name: &[u8]) -> bool {
    line.len() > name.len() && line[..name.len()].eq_ignore_ascii_case(name) && line[name.len()] == b':'
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

/// What went wrong, with the server's reply code and answer when it answered as an SMTP server.
fn classify(error: &SmtpError) -> SmtpDeliveryError {
    let code = error.status().and_then(|code| code.to_string().parse::<u16>().ok());
    let kind = if code.is_some_and(|code| AUTH_CODES.contains(&code)) {
        FailureKind::Auth
    } else if error.is_permanent() {
        FailureKind::Refused
    } else if error.is_transient() {
        FailureKind::Temporary
    } else if error.is_tls() || (error.is_client() && error.to_string().contains("STARTTLS")) {
        FailureKind::Tls
    } else if error.is_timeout() || !(error.is_client() || error.is_response()) {
        FailureKind::Connect
    } else {
        FailureKind::Other
    };
    let reply = error.source().map(ToString::to_string);
    SmtpDeliveryError::new(kind, code, reply.as_deref())
}

/// The framework error of a failed delivery.
///
/// WHY: the framework keeps its "do not try again" marker (`Refused`) out of its public API, so a refusal for good is
/// tried again like any failure, within the attempts of the job that sends it (ADR-compat-foundation-smtp-transport).
fn failed(error: SmtpDeliveryError) -> laravel::Error {
    let status = if matches!(
        error.kind,
        FailureKind::Refused | FailureKind::Auth | FailureKind::Blocked
    ) {
        502
    } else {
        503
    };
    laravel::Error::new(status, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIME: &[u8] = b"Message-ID: <1@app.example>\r\nFrom: \"Shop A\" <hello@app.example>\r\nReply-To: <shop@a.example>\r\nSubject: Hi\r\n\r\nFrom: body line\r\n";

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn the_from_header_is_replaced_and_nothing_else() {
        let rewritten = text(&rewrite_from(MIME, "noreply@shop-a.example", "Shop A").expect("rewrite"));
        assert!(
            rewritten.contains("From: \"Shop A\" <noreply@shop-a.example>\r\n"),
            "{rewritten}"
        );
        assert!(!rewritten.contains("hello@app.example"), "{rewritten}");
        assert!(rewritten.contains("Reply-To: <shop@a.example>\r\nSubject: Hi\r\n\r\nFrom: body line\r\n"));
        assert!(rewritten.starts_with("Message-ID: <1@app.example>\r\n"));
    }

    #[test]
    fn a_folded_from_header_is_replaced_whole() {
        let folded = b"From: \"A very long name\"\r\n <hello@app.example>\r\nSubject: Hi\r\n\r\nbody";
        let rewritten = text(&rewrite_from(folded, "noreply@shop-a.example", "").expect("rewrite"));
        assert_eq!(rewritten, "From: <noreply@shop-a.example>\r\nSubject: Hi\r\n\r\nbody");
    }

    #[test]
    fn a_name_with_accents_is_encoded() {
        let rewritten = text(&rewrite_from(MIME, "noreply@shop-a.example", "Cửa hàng Ánh").expect("rewrite"));
        let header = rewritten.lines().find(|line| line.starts_with("From:")).expect("from");
        assert!(
            header.contains("=?utf-8?") && header.contains("<noreply@shop-a.example>"),
            "{header}"
        );
    }

    #[test]
    fn a_message_without_a_from_header_is_refused() {
        assert!(rewrite_from(b"Subject: Hi\r\n\r\nFrom: body", "a@b.example", "").is_err());
    }

    #[test]
    fn a_limited_store_connects_to_the_checked_addresses_never_to_the_name() {
        let checked = HostCheck::Checked(vec![
            "203.0.113.7".parse().expect("ip"),
            "2001:4860:4860::8888".parse().expect("ip"),
        ]);
        assert_eq!(
            connect_targets("smtp.shop-c.example", &checked),
            ["203.0.113.7", "2001:4860:4860::8888"]
        );
        assert_eq!(
            connect_targets("smtp.root.example", &HostCheck::Unrestricted),
            ["smtp.root.example"]
        );
        assert!(connect_targets("10.0.0.1", &HostCheck::Internal).is_empty());
        // The certificate is still checked against the name typed, not the address connected to.
        assert_eq!(tls_domain(" smtp.shop-c.example "), "smtp.shop-c.example");
        assert_eq!(tls_domain("[2606:4700::1111]"), "2606:4700::1111");
        assert!(connect_targets("nowhere.example", &HostCheck::Unresolved).is_empty());
    }

    #[test]
    fn an_unreachable_server_is_refused_as_blocked_or_as_a_connection_failure() {
        assert_eq!(refusal(&HostCheck::Internal), Some(FailureKind::Blocked));
        assert_eq!(refusal(&HostCheck::Unresolved), Some(FailureKind::Connect));
        assert_eq!(refusal(&HostCheck::Unrestricted), None);
        assert_eq!(refusal(&HostCheck::Checked(Vec::new())), None);
    }

    #[test]
    fn the_greeting_of_an_address_is_a_literal() {
        assert_eq!(
            client_id("203.0.113.5"),
            ClientId::Ipv4("203.0.113.5".parse().expect("ip"))
        );
        assert_eq!(client_id("[::1]"), ClientId::Ipv6("::1".parse().expect("ip")));
        assert_eq!(client_id("shop.example"), ClientId::Domain("shop.example".into()));
    }

    #[test]
    fn the_greeting_uses_the_host_of_the_site_address() {
        assert_eq!(
            host_of("https://shop.example:8443/x?y").as_deref(),
            Some("shop.example")
        );
        assert_eq!(host_of("http://user@shop.example").as_deref(), Some("shop.example"));
        assert_eq!(host_of("http://[::1]:8080/").as_deref(), Some("[::1]"));
        assert_eq!(host_of("shop.example").as_deref(), Some("shop.example"));
        assert_eq!(host_of("https://"), None);
    }
}
