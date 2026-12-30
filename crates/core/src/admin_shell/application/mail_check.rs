//! Whether a store's mail really goes out, and the test mail of the Email & SMTP tab: one assessment shared by the
//! tab's warnings and the `mail_delivery` check of `gp247:doctor`.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-mail-delivery-warning
// @aidlc-story US-admin-shell-mail-test-send
// @aidlc-story US-system-cli-doctor-mail-delivery
// @aidlc-adr ADR-admin-shell-mail-test-and-warning

use laravel::config::mail::MailerConfig;
use laravel::mail::{Mailable, Message};
use serde::Serialize;

use crate::compat_foundation::application::outbound::{self, FailureKind, MailStore, Route, SmtpFailure};
use crate::compat_foundation::domain::mail_route::{DefaultReason, is_on};
use crate::kernel::StoreId;

/// Setting turning a store's mail on (code `email_action`).
pub const MAIL_SWITCH: &str = "email_action_mode";

/// Something that keeps a store's mail from reaching anybody.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-delivery-warning
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailWarning {
    /// Mail is on but only written to the log (`MAIL_MAILER=log`, no SMTP).
    LogOnly,
    /// SMTP is on but no host is saved; mail goes through the default mailer.
    SmtpHostMissing,
    /// The last mail sent over SMTP failed.
    LastSmtpFailure(SmtpFailure),
}

impl MailWarning {
    /// Key of the warning (labels, `data-testid`, doctor output).
    pub const fn key(&self) -> &'static str {
        match self {
            Self::LogOnly => "log_only",
            Self::SmtpHostMissing => "smtp_host_missing",
            Self::LastSmtpFailure(_) => "last_smtp_failure",
        }
    }
}

/// What the assessment of a store needs to know.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-delivery-warning
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailState {
    /// The store's mail switch is on.
    pub mail_on: bool,
    /// Where its mail goes.
    pub route: Route,
    /// The application's default mailer only writes to the log.
    pub default_is_log: bool,
    /// The last SMTP failure of the store, within a week.
    pub last_failure: Option<SmtpFailure>,
}

/// The warnings of `state`, most urgent first.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-delivery-warning
pub fn assess(state: &MailState) -> Vec<MailWarning> {
    let mut warnings = Vec::new();
    if state.route == Route::Default(DefaultReason::HostMissing) {
        warnings.push(MailWarning::SmtpHostMissing);
    }
    if state.mail_on && matches!(state.route, Route::Default(_)) && state.default_is_log {
        warnings.push(MailWarning::LogOnly);
    }
    if let Some(failure) = state.last_failure {
        warnings.push(MailWarning::LastSmtpFailure(failure));
    }
    warnings
}

/// The state of `store` now.
///
/// # Errors
///
/// Container, database or cache failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-delivery-warning
pub async fn state_for(store: &StoreId) -> laravel::Result<MailState> {
    let resolved = outbound::resolve(store).await?;
    let mail = &laravel::config().mail;
    Ok(MailState {
        mail_on: is_on(&outbound::effective_settings(store).await?, MAIL_SWITCH),
        route: resolved.route,
        default_is_log: matches!(mail.mailers.get(&mail.default), Some(MailerConfig::Log)),
        // WHY: a store that follows the root store sends with the root store's account, so its failures are the root's.
        // WHY not an error: it only explains a warning, and another version of the application may have written it.
        last_failure: outbound::last_failure(&resolved.owner).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read the last SMTP failure");
            None
        }),
    })
}

/// The warnings of `store` now.
///
/// # Errors
///
/// Container, database or cache failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-delivery-warning
pub async fn warnings_for(store: &StoreId) -> laravel::Result<Vec<MailWarning>> {
    Ok(assess(&state_for(store).await?))
}

/// A warning as the Email & SMTP tab shows it: its key, and for a failure when and why.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-delivery-warning
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WarningView {
    /// Warning key.
    pub kind: &'static str,
    /// Translated text.
    pub text: String,
    /// Unix time of the failure.
    pub at: Option<i64>,
    /// What failed.
    pub failure: Option<&'static str>,
    /// SMTP reply code.
    pub code: Option<u16>,
}

impl WarningView {
    /// View of `warning` with its translated `text`.
    pub fn new(warning: MailWarning, text: String) -> Self {
        let failure = match warning {
            MailWarning::LastSmtpFailure(failure) => Some(failure),
            _ => None,
        };
        Self {
            kind: warning.key(),
            text,
            at: failure.map(|failure| failure.at),
            failure: failure.map(|failure| FailureKind::as_str(failure.kind)),
            code: failure.and_then(|failure| failure.code),
        }
    }
}

/// The test mail of the Email & SMTP tab.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-test-send
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailTest {
    /// The store whose settings are tested.
    pub store: StoreId,
    /// Subject.
    pub subject: String,
    /// The only paragraph.
    pub body: String,
}

impl Mailable for MailTest {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(self.subject.as_str())
            .text(self.body.clone())
            .with(MailStore::new(&self.store)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat_foundation::domain::mail_route::{SmtpAccount, TlsMode};

    fn account() -> SmtpAccount {
        SmtpAccount {
            host: "smtp.example.com".into(),
            port: 587,
            tls: TlsMode::Required,
            user: String::new(),
            password: String::new(),
            from: String::new(),
            name: String::new(),
        }
    }

    fn state(mail_on: bool, route: Route, default_is_log: bool) -> MailState {
        MailState {
            mail_on,
            route,
            default_is_log,
            last_failure: None,
        }
    }

    #[test]
    fn mail_only_written_to_the_log_is_reported_when_mail_is_on() {
        let log_only = state(true, Route::Default(DefaultReason::SmtpOff), true);
        assert_eq!(assess(&log_only), [MailWarning::LogOnly]);
        assert!(assess(&state(false, Route::Default(DefaultReason::SmtpOff), true)).is_empty());
        assert!(assess(&state(true, Route::Default(DefaultReason::SmtpOff), false)).is_empty());
        assert!(assess(&state(true, Route::Smtp(account()), true)).is_empty());
    }

    #[test]
    fn smtp_without_a_host_is_reported_before_the_log_warning() {
        let missing = state(true, Route::Default(DefaultReason::HostMissing), true);
        assert_eq!(assess(&missing), [MailWarning::SmtpHostMissing, MailWarning::LogOnly]);
    }

    #[test]
    fn the_last_smtp_failure_is_reported_with_its_details() {
        let failure = SmtpFailure {
            at: 1_800_000_000,
            kind: FailureKind::Auth,
            code: Some(535),
        };
        let mut failed = state(true, Route::Smtp(account()), false);
        failed.last_failure = Some(failure);
        let warnings = assess(&failed);
        assert_eq!(warnings, [MailWarning::LastSmtpFailure(failure)]);
        let view = WarningView::new(warnings[0], "text".into());
        assert_eq!(
            (view.kind, view.at, view.failure, view.code),
            ("last_smtp_failure", Some(1_800_000_000), Some("auth"), Some(535))
        );
        assert_eq!(MailWarning::LogOnly.key(), "log_only");
        assert_eq!(MailWarning::SmtpHostMissing.key(), "smtp_host_missing");
    }
}
