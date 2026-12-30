//! Health checks of the storefront (ADR-storefront-customer-credentials decision 5): settings that contradict each
//! other without stopping the shop, so somebody has to say it.
// @aidlc-unit storefront
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-story US-LW-checkout-payment-note
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-customer-credentials
// @aidlc-adr ADR-storefront-checkout-payment-methods

use gp247_core::kernel::StoreId;
use gp247_core::system_cli::application::health_checks::{CheckFuture, HealthCheck};
use gp247_core::system_cli::domain::health::AlertFix;
use gp247_core::system_cli::domain::health::{HealthLevel, HealthReport};
use laravel::db;

use crate::compat_foundation::application::settings::{effective, is_on};
use crate::payment_request::application::service::PaymentContext;
use crate::storefront::application::captcha::{self, Guard};
use crate::storefront::application::customer_auth::verification;
use crate::storefront::application::mail::MAIL_MODE;

/// `customer_verify_without_mail`: stores asking customers to confirm their address while sending no messages. Nobody is
/// held back there, so the confirmation the owner asked for does not happen.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub struct VerifyWithoutMailCheck;

/// The report for the stores whose confirmation cannot happen.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub fn report(stores: Vec<String>) -> HealthReport {
    if stores.is_empty() {
        return HealthReport::new(
            HealthLevel::Ok,
            "confirmation links can be sent where they are asked for",
        );
    }
    HealthReport::new(
        HealthLevel::Warning,
        format!(
            "{} store(s) ask customers to confirm their e-mail but send no messages; turn messages on in the store's \
             e-mail settings",
            stores.len()
        ),
    )
    .with_items(stores)
}

/// Id and code of the stores that are open.
async fn open_stores() -> laravel::Result<Vec<(StoreId, String)>> {
    let rows = db::query!("SELECT id, code FROM gp247_admin_store WHERE status = 1 ORDER BY id")
        .select_as::<(String, String)>()
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, code)| StoreId::parse(&id).ok().map(|store| (store, code)))
        .collect())
}

impl HealthCheck for VerifyWithoutMailCheck {
    fn name(&self) -> &'static str {
        "customer_verify_without_mail"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "config/email",
            label: "admin.contact.readiness_fix_mail",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let mut silent = Vec::new();
            for (store, code) in open_stores().await? {
                let values = effective(&store).await?;
                if is_on(&values, verification::SETTING) && !is_on(&values, MAIL_MODE) {
                    silent.push(code);
                }
            }
            Ok(report(silent))
        })
    }
}

/// `checkout_without_payment_method`: stores whose checkout asks how to pay while nothing can be chosen, so nobody can
/// order there (a new site starts this way: every bundled payment plugin is off).
///
/// AI-DLC: unit storefront · story US-LW-checkout-payment-note
pub struct CheckoutWithoutPaymentCheck;

impl HealthCheck for CheckoutWithoutPaymentCheck {
    fn name(&self) -> &'static str {
        "checkout_without_payment_method"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "extension",
            label: "admin.alerts.fix_plugins",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let context = PaymentContext::load().await?;
            let mut closed = Vec::new();
            for (store, code) in open_stores().await? {
                if is_on(&effective(&store).await?, "use_payment")
                    && !context.gateways.has_checkout_method(&store, &context.snapshot)
                {
                    closed.push(code);
                }
            }
            if closed.is_empty() {
                return Ok(HealthReport::new(
                    HealthLevel::Ok,
                    "every store that asks how to pay has a payment method",
                ));
            }
            Ok(HealthReport::new(
                HealthLevel::Warning,
                format!(
                    "{} store(s) cannot take an order: the checkout asks for a payment method and none is on; turn a \
                     payment plugin on, or stop asking in the order settings",
                    closed.len()
                ),
            )
            .with_items(closed))
        })
    }
}

/// `captcha_not_running`: stores guarding a form with a captcha that does not run, so the form is not guarded.
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub struct CaptchaNotRunningCheck;

impl HealthCheck for CaptchaNotRunningCheck {
    fn name(&self) -> &'static str {
        "captcha_not_running"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "extension",
            label: "admin.alerts.fix_plugins",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let mut open = Vec::new();
            for (store, code) in open_stores().await? {
                for page in [captcha::REGISTER, captcha::FORGOT, captcha::CHECKOUT, captcha::REVIEW] {
                    if matches!(captcha::guard(&store, page).await?, Guard::NotRunning) {
                        open.push(format!("{code}: {page}"));
                    }
                }
            }
            if open.is_empty() {
                return Ok(HealthReport::new(HealthLevel::Ok, "every guarded form has its captcha"));
            }
            Ok(HealthReport::new(
                HealthLevel::Warning,
                format!(
                    "{} form(s) ask for a captcha that does not run and are open to robots; turn its plugin on and \
                     finish its settings, or choose another",
                    open.len()
                ),
            )
            .with_items(open))
        })
    }
}
