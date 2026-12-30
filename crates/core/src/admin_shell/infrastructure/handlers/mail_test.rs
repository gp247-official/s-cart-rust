//! Test mail of the Email & SMTP tab: sent at once, with the saved settings of the store the administrator works on,
//! the way real mail goes (SMTP when the store uses it, else the default mailer), and the outcome flashed back.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-mail-test-send
// @aidlc-adr ADR-admin-shell-mail-test-and-warning

use laravel::auth::Auth;
use laravel::config::mail::MailerConfig;
use laravel::inertia;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::time::ToSpan;
use serde::Serialize;

use crate::admin_shell::application::core_config::{EMAIL, HUB_PATH};
use crate::admin_shell::application::mail_check::MailTest;
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::application::translator::{Translator, translator};
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::compat_foundation::application::outbound::{self, Route, SmtpDeliveryError};
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::kernel::StoreId;

/// Flash key of the outcome of a test mail.
pub const MAIL_TEST_FLASH: &str = "gp247_mail_test";
/// Test mails an administrator may send within [`WINDOW_MINUTES`].
const TESTS_PER_WINDOW: u32 = 5;
/// Span of the test-mail limit.
const WINDOW_MINUTES: i64 = 10;

/// Where to send the test mail.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-test-send
#[laravel::input]
#[validate(authenticated)]
pub struct MailTestRequest {
    /// Recipient: any e-mail address, the administrator's own by default.
    #[validate(required, email, max_length(150))]
    to: String,
}

/// Outcome of a test mail, as the tab shows it.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-test-send
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailTestOutcome {
    /// `sent`, `logged`, `failed` or `throttled`.
    pub status: &'static str,
    /// Translated message.
    pub message: String,
}

/// URL of the test-mail action.
pub fn test_url() -> String {
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    format!("{prefix}/{HUB_PATH}/{EMAIL}/test")
}

/// Sends the test mail and flashes what became of it.
///
/// # Errors
///
/// Authentication, configuration, cache or translation failures; a malformed address comes back as a field error, a
/// recipient the server refuses as a `failed` outcome.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-mail-test-send
pub async fn send(
    store: AdminStore,
    auth: Auth<AdminUser>,
    Valid(request): Valid<MailTestRequest>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let user = auth.user().await?.ok_or_else(|| laravel::abort(403))?;
    let counter = format!("gp247-admin-mail-test|{}", user.id);
    let outcome = if rate_limit::attempt(&counter, Limit::per(TESTS_PER_WINDOW, WINDOW_MINUTES.minutes()))
        .await?
        .is_err()
    {
        MailTestOutcome {
            status: "throttled",
            message: labels.get("admin.mail_test.throttled", &[]),
        }
    } else {
        deliver(&store, &request.to, &labels).await?
    };
    inertia::flash(MAIL_TEST_FLASH, outcome)?;
    Ok(Redirect::back())
}

/// Sends the test mail of `store` to `to`; a delivery failure is an outcome, not an error.
async fn deliver(store: &AdminStore, to: &str, labels: &Translator) -> laravel::Result<MailTestOutcome> {
    let store = store.store().clone();
    let app_name = laravel::config().section::<laravel::config::app::App>().name.clone();
    let letter = MailTest {
        store: store.clone(),
        subject: labels.get("admin.mail_test.subject", &[("app", app_name.as_str())]),
        body: labels.get("admin.mail_test.body", &[("app", app_name.as_str())]),
    };
    let (route, pending) = outbound::routed(&store, to).await?;
    let sent = pending.send(letter).await;
    let mailer = route.mailer();
    let logged = matches!(laravel::config().mail.mailers.get(&mailer), Some(MailerConfig::Log));
    Ok(match (sent, &route) {
        (Err(error), _) => MailTestOutcome {
            status: "failed",
            message: labels.get(
                "admin.mail_test.failed",
                &[("error", failure_text(&store, &error, labels).as_str())],
            ),
        },
        (Ok(_), Route::Smtp(_)) => MailTestOutcome {
            status: "sent",
            message: labels.get("admin.mail_test.sent_smtp", &[("to", to)]),
        },
        (Ok(_), Route::Default(_)) if logged => MailTestOutcome {
            status: "logged",
            message: labels.get("admin.mail_test.logged", &[]),
        },
        (Ok(_), Route::Default(_)) => MailTestOutcome {
            status: "sent",
            message: labels.get(
                "admin.mail_test.sent_default",
                &[("to", to), ("mailer", mailer.as_str())],
            ),
        },
    })
}

/// What the administrator is told about a failed test mail: what failed, and the code and answer of the SMTP server
/// when it answered as one. Anything else (a non-SMTP service on the port, a database error) gets a fixed text, so the
/// button cannot be used to read what other services on the network answer; the details stay in the log.
fn failure_text(store: &StoreId, error: &laravel::Error, labels: &Translator) -> String {
    let Some(delivery) = error.downcast_ref::<SmtpDeliveryError>() else {
        tracing::warn!(store = %store, %error, "the test mail could not be sent");
        return labels.get("admin.mail_test.reason.other", &[]);
    };
    let reason = labels.get(&format!("admin.mail_test.reason.{}", delivery.kind.as_str()), &[]);
    match (delivery.code, delivery.reply()) {
        (Some(code), Some(reply)) => format!("{reason} — {code} {reply}"),
        (Some(code), None) => format!("{reason} — {code}"),
        _ => reason,
    }
}
