//! What the store must have set before shoppers can pay with a payment method (S-Cart PHP
//! `PaymentSettings::readiness`): one source of these checks for every payment plugin.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-plugin-readiness-check

use serde::Serialize;

/// Outcome of one check.
///
/// AI-DLC: unit payment-request · story US-payment-request-plugin-readiness-check
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    /// Passed.
    Ok,
    /// Shoppers cannot pay with the method.
    Error,
}

/// Where to fix a failed check.
///
/// AI-DLC: unit payment-request · story US-payment-request-plugin-readiness-check
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    /// Shop configuration → Order (`use_payment`).
    OrderSettings,
    /// Extensions → Plugins (the plugin switch of the store).
    Plugins,
}

impl Fix {
    /// Translation key of the link to the screen.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::OrderSettings => "admin.payment.fix_order_tab",
            Self::Plugins => "admin.payment.fix_plugins",
        }
    }
}

/// One readiness check.
///
/// AI-DLC: unit payment-request · story US-payment-request-plugin-readiness-check
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// Stable key (`payment_enabled`, `provider_enabled`).
    pub key: &'static str,
    /// Outcome.
    pub state: CheckState,
    /// Translation key of the message.
    pub message_key: &'static str,
    /// Where to fix it (failed checks only).
    pub fix: Option<Fix>,
}

/// Whether a stored `use_payment` value turns the payment step on (PHP: anything but `''` and `'0'`).
///
/// AI-DLC: unit payment-request · story US-payment-request-plugin-readiness-check
pub fn payment_on(value: &str) -> bool {
    !matches!(value.trim(), "" | "0")
}

/// The checks for a store whose `use_payment` value is `use_payment`; `provider_enabled` is given when a plugin asks
/// about itself.
///
/// AI-DLC: unit payment-request · story US-payment-request-plugin-readiness-check
pub fn checks(use_payment: &str, provider_enabled: Option<bool>) -> Vec<Check> {
    let mut checks = vec![if payment_on(use_payment) {
        Check {
            key: "payment_enabled",
            state: CheckState::Ok,
            message_key: "admin.payment.ready_payment_on",
            fix: None,
        }
    } else {
        Check {
            key: "payment_enabled",
            state: CheckState::Error,
            message_key: "admin.payment.warn_payment_off",
            fix: Some(Fix::OrderSettings),
        }
    }];
    if let Some(enabled) = provider_enabled {
        checks.push(if enabled {
            Check {
                key: "provider_enabled",
                state: CheckState::Ok,
                message_key: "admin.payment.ready_provider",
                fix: None,
            }
        } else {
            Check {
                key: "provider_enabled",
                state: CheckState::Error,
                message_key: "admin.payment.warn_provider_off",
                fix: Some(Fix::Plugins),
            }
        });
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payment_is_off_only_for_empty_or_zero() {
        assert!(payment_on("1"));
        assert!(payment_on("yes"));
        assert!(!payment_on(""));
        assert!(!payment_on(" 0 "));
    }

    #[test]
    fn a_plugin_sees_both_checks_with_where_to_fix_them() {
        let all = checks("0", Some(false));
        assert_eq!(
            all.iter().map(|c| (c.key, c.state, c.fix)).collect::<Vec<_>>(),
            vec![
                ("payment_enabled", CheckState::Error, Some(Fix::OrderSettings)),
                ("provider_enabled", CheckState::Error, Some(Fix::Plugins)),
            ]
        );
        let fine = checks("1", None);
        assert_eq!(fine.len(), 1);
        assert_eq!(fine[0].state, CheckState::Ok);
    }
}
