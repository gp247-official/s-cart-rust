//! `mail_delivery` check of `gp247:doctor`: the warnings of the Email & SMTP tab, for the root store and every store
//! with an SMTP host of its own or its mail switched on. Reads settings and the last failure only; never connects to a
//! mail server.
// @aidlc-unit system-cli
// @aidlc-story US-system-cli-doctor-mail-delivery
// @aidlc-adr ADR-admin-shell-mail-test-and-warning

use crate::system_cli::domain::health::AlertFix;
use laravel::db;

use super::health_checks::{CheckFuture, HealthCheck};
use super::precondition::Precondition;
use crate::admin_shell::application::mail_check::{MAIL_SWITCH, MailState, MailWarning, state_for, warnings_for};
use crate::compat_foundation::application::outbound::{Route, effective_settings};
use crate::compat_foundation::domain::mail_route::{SMTP_FROM, SMTP_HOST};
use crate::kernel::StoreId;
use crate::system_cli::domain::health::{HealthLevel, HealthReport};

/// Sender of the framework's sample settings, used when nobody chose another.
const SAMPLE_SENDER: &str = "hello@example.com";

/// What the root store does with its mail.
///
/// AI-DLC: unit system-cli · story US-system-cli-doctor-mail-delivery
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootMail {
    /// Its mail is switched on.
    On,
    /// Switched off; links that reset a password do not ask the switch and still go out.
    Off,
    /// Switched off, and nothing is set up that would send those links.
    OffWithoutTransport,
}

/// `mail_delivery`: mail that is on must reach somebody, and mail that is off is said to be off.
///
/// AI-DLC: unit system-cli · story US-system-cli-doctor-mail-delivery
pub struct MailDeliveryCheck;

impl MailDeliveryCheck {
    /// Report of `found`: every store with its warnings.
    ///
    /// `sample_sender` — letters really go out, but from the sender of the sample settings.
    pub fn assess(found: &[(StoreId, Vec<MailWarning>)], sample_sender: bool, root: RootMail) -> HealthReport {
        let mut items: Vec<String> = found
            .iter()
            .flat_map(|(store, warnings)| warnings.iter().map(move |warning| item(store, *warning)))
            .collect();
        if sample_sender {
            items.push(format!(
                "sample_sender — mail is sent as {SAMPLE_SENDER}, which many servers refuse; set MAIL_FROM_ADDRESS to an address of your domain"
            ));
        }
        if items.is_empty() {
            // WHY not a warning: a new site is like this, and its owner may want no mail; saying that it can go out
            // would hide that a forgotten password cannot be reset.
            return match root {
                RootMail::On => HealthReport::new(HealthLevel::Ok, "mail of every store can go out"),
                RootMail::Off => HealthReport::new(
                    HealthLevel::Info,
                    "mail of the root store is switched off: only links that reset a password go out",
                )
                .with_notice("admin.alerts.mail_off", &[]),
                RootMail::OffWithoutTransport => HealthReport::new(
                    HealthLevel::Info,
                    "mail of the root store is switched off and nothing is set up to send it: links that reset a \
                     password, administrators' included, reach nobody; see the Email & SMTP tab of the admin",
                )
                .with_notice("admin.alerts.mail_off_without_transport", &[]),
            };
        }
        HealthReport::new(
            HealthLevel::Warning,
            "some mail does not reach anybody; see the Email & SMTP tab of the admin",
        )
        .with_items(items)
    }
}

/// One line of the report: store, warning key and what to do.
fn item(store: &StoreId, warning: MailWarning) -> String {
    let advice = match warning {
        MailWarning::LogOnly => {
            "mail is on but only written to the log (whole messages, links that reset passwords included, when LOG_LEVEL is \
             info or lower); set MAIL_MAILER or turn SMTP on with a host"
                .to_string()
        }
        MailWarning::SmtpHostMissing => "SMTP is on but no host is saved; mail goes through MAIL_MAILER".to_string(),
        MailWarning::LastSmtpFailure(failure) => format!(
            "the last mail sent over SMTP failed ({}{}); send a test mail from the Email & SMTP tab",
            failure.kind.as_str(),
            failure.code.map(|code| format!(", code {code}")).unwrap_or_default()
        ),
    };
    format!("store {store}: {} — {advice}", warning.key())
}

/// A store id read from the configuration table.
#[derive(Debug, db::FromRow)]
struct StoreRow {
    store_id: String,
}

/// The root store, then every other store with an SMTP host of its own or its mail switch saved on.
async fn stores_to_check() -> laravel::Result<Vec<StoreId>> {
    let root = StoreId::ROOT;
    let global = StoreId::GLOBAL;
    let others: Vec<StoreRow> = db::query!(
        "SELECT DISTINCT store_id FROM gp247_admin_config WHERE key IN ({SMTP_HOST}, {MAIL_SWITCH}) AND store_id <> {root} AND store_id <> {global} AND TRIM(COALESCE(value, '')) NOT IN ('', '0') ORDER BY store_id"
    )
    .select_as()
    .await?;
    let mut stores = vec![StoreId::root()];
    stores.extend(others.iter().filter_map(|row| StoreId::parse(&row.store_id).ok()));
    Ok(stores)
}

/// What the root store in `state` does with its mail.
fn root_mail(state: &MailState) -> RootMail {
    if state.mail_on {
        RootMail::On
    } else if state.default_is_log && matches!(state.route, Route::Default(_)) {
        RootMail::OffWithoutTransport
    } else {
        RootMail::Off
    }
}

/// Whether the root store in `state` sends letters, and they carry the sender of the sample settings.
async fn sends_as_the_sample(state: &MailState) -> laravel::Result<bool> {
    if laravel::config().mail.from.email() != SAMPLE_SENDER {
        return Ok(false);
    }
    let own_sender = effective_settings(&StoreId::root())
        .await?
        .get(SMTP_FROM)
        .is_some_and(|from| !from.trim().is_empty());
    let by_default_mailer = matches!(state.route, Route::Default(_));
    Ok(state.mail_on && !(by_default_mailer && state.default_is_log) && (by_default_mailer || !own_sender))
}

impl HealthCheck for MailDeliveryCheck {
    fn name(&self) -> &'static str {
        "mail_delivery"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "config/email",
            label: "admin.contact.readiness_fix_mail",
        })
    }

    fn needs(&self) -> Precondition {
        Precondition::Database
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let mut found = Vec::new();
            for store in stores_to_check().await? {
                let warnings = warnings_for(&store).await?;
                found.push((store, warnings));
            }
            let root = state_for(&StoreId::root()).await?;
            Ok(Self::assess(
                &found,
                sends_as_the_sample(&root).await?,
                root_mail(&root),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat_foundation::application::outbound::{FailureKind, SmtpFailure};

    #[test]
    fn no_warning_reports_ok_and_warnings_list_every_store() {
        assert_eq!(
            MailDeliveryCheck::assess(&[(StoreId::root(), vec![])], false, RootMail::On).level,
            HealthLevel::Ok
        );
        let failure = SmtpFailure {
            at: 1,
            kind: FailureKind::Auth,
            code: Some(535),
        };
        let report = MailDeliveryCheck::assess(
            &[(
                StoreId::root(),
                vec![MailWarning::LogOnly, MailWarning::LastSmtpFailure(failure)],
            )],
            false,
            RootMail::On,
        );
        assert_eq!(report.level, HealthLevel::Warning);
        assert_eq!(report.items.len(), 2);
        assert!(report.items[0].starts_with("store 1: log_only"), "{:?}", report.items);
        assert!(report.items[1].contains("(auth, code 535)"), "{:?}", report.items);
        let missing = MailDeliveryCheck::assess(
            &[(StoreId::root(), vec![MailWarning::SmtpHostMissing])],
            false,
            RootMail::Off,
        );
        assert_eq!(missing.level, HealthLevel::Warning, "a fault outranks mail that is off");
        assert!(missing.items[0].contains("smtp_host_missing"));
    }
}
