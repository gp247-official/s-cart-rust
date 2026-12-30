//! Security headers screen: one switch per header and the HSTS settings, for administrators only (the route rule of the
//! provider), saved all at once (S-Cart PHP `SecurityHeadersSettingsForm`).
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-settings
// @aidlc-story US-security-headers-hsts-opt-in
// @aidlc-story US-security-headers-emergency-off
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::CoreConfig;
use crate::admin_shell::AdminUser;
use crate::admin_shell::application::translator::trans;
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::security_headers::application::grants::SecurityHeaderGrants;
use crate::security_headers::application::settings::{SettingsInput, current, save, site_is_https};
use crate::security_headers::domain::hsts::MaxAgeStep;
use crate::security_headers::domain::policy::{HeaderPolicy, SecurityHeader};

/// Settings as the form posts them. The four header switches and the period are required, so a partial request can
/// never switch a header off by leaving it out; the HSTS options are off when absent.
#[laravel::input]
#[validate(authenticated)]
pub struct SecurityHeadersForm {
    #[validate(required)]
    frame: Option<bool>,
    #[validate(required)]
    nosniff: Option<bool>,
    #[validate(required)]
    referrer: Option<bool>,
    #[validate(required)]
    permissions: Option<bool>,
    #[serde(default)]
    hsts_enabled: bool,
    #[validate(required)]
    hsts_max_age: Option<u64>,
    #[serde(default)]
    hsts_subdomains: bool,
    #[serde(default)]
    hsts_preload: bool,
}

impl SecurityHeadersForm {
    /// The submitted settings; a missing header switch (impossible after validation) stays on.
    fn input(&self) -> SettingsInput {
        SettingsInput {
            frame: self.frame.unwrap_or(true),
            nosniff: self.nosniff.unwrap_or(true),
            referrer: self.referrer.unwrap_or(true),
            permissions: self.permissions.unwrap_or(true),
            hsts_enabled: self.hsts_enabled,
            hsts_max_age: self.hsts_max_age.unwrap_or_default(),
            hsts_subdomains: self.hsts_subdomains,
            hsts_preload: self.hsts_preload,
        }
    }
}

/// Values of the form fields.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct SettingsView {
    frame: bool,
    nosniff: bool,
    referrer: bool,
    permissions: bool,
    hsts_enabled: bool,
    hsts_max_age: u32,
    hsts_subdomains: bool,
    hsts_preload: bool,
}

impl From<&HeaderPolicy> for SettingsView {
    /// Field values of a policy.
    fn from(policy: &HeaderPolicy) -> Self {
        let hsts = policy.hsts();
        Self {
            frame: policy.is_on(SecurityHeader::FrameOptions),
            nosniff: policy.is_on(SecurityHeader::ContentTypeOptions),
            referrer: policy.is_on(SecurityHeader::ReferrerPolicy),
            permissions: policy.is_on(SecurityHeader::PermissionsPolicy),
            hsts_enabled: hsts.enabled(),
            hsts_max_age: hsts.max_age().seconds(),
            hsts_subdomains: hsts.subdomains(),
            hsts_preload: hsts.preload(),
        }
    }
}

impl SettingsView {
    /// Names of the fields whose value differs in `other`.
    fn changed_fields(&self, other: &Self) -> Vec<&'static str> {
        [
            ("frame", self.frame != other.frame),
            ("nosniff", self.nosniff != other.nosniff),
            ("referrer", self.referrer != other.referrer),
            ("permissions", self.permissions != other.permissions),
            ("hsts_enabled", self.hsts_enabled != other.hsts_enabled),
            ("hsts_max_age", self.hsts_max_age != other.hsts_max_age),
            ("hsts_subdomains", self.hsts_subdomains != other.hsts_subdomains),
            ("hsts_preload", self.hsts_preload != other.hsts_preload),
        ]
        .into_iter()
        .filter_map(|(name, changed)| changed.then_some(name))
        .collect()
    }
}

/// One `max-age` step offered.
#[derive(Debug, Serialize)]
struct StepView {
    seconds: u32,
    label: String,
    at_least_a_year: bool,
}

/// One browser feature an extension keeps usable.
#[derive(Debug, Serialize)]
struct GrantView {
    feature: &'static str,
    source: String,
}

/// The screen, with the settings in force.
///
/// # Errors
///
/// Registry failures.
///
/// AI-DLC: unit security-headers · story US-security-headers-settings
pub async fn show() -> laravel::Result<Page> {
    let policy = current().await;
    let grants = laravel::resolve::<SecurityHeaderGrants>().await?;
    let steps: Vec<StepView> = MaxAgeStep::ALL
        .into_iter()
        .map(|step| StepView {
            seconds: step.seconds(),
            label: format!("admin.security_headers.step_{}", step.seconds()),
            at_least_a_year: step >= MaxAgeStep::OneYear,
        })
        .collect();
    let granted: Vec<GrantView> = grants
        .all()
        .iter()
        .map(|grant| GrantView {
            feature: grant.feature.directive(),
            source: grant.source.clone(),
        })
        .collect();
    Ok(inertia::render(
        "core::security/SecurityHeaders",
        props! {
            "settings" => SettingsView::from(&policy),
            "steps" => steps,
            "granted" => granted,
            "site_is_https" => site_is_https(),
            "emergency_off" => !laravel::config().section::<CoreConfig>().security_headers,
        },
    ))
}

/// Saves every setting; a broken HSTS rule refuses the whole save with the message on its field.
///
/// # Errors
///
/// Field errors for broken HSTS rules; database or cache failures.
///
/// AI-DLC: unit security-headers · story US-security-headers-settings
pub async fn update(
    Authenticated(admin): Authenticated<AdminUser>,
    Valid(form): Valid<SecurityHeadersForm>,
) -> laravel::Result<Redirect> {
    let before = SettingsView::from(&current().await);
    let policy = match save(&form.input()).await? {
        Ok(policy) => policy,
        Err(invalid) => {
            let mut errors = InvalidInput::new();
            errors.add(invalid.field(), trans(invalid.message_key(), &[]).await?);
            return Err(errors.into());
        }
    };
    // WHY a log line beside the operation log: it names the settings that moved, not only what was submitted.
    tracing::info!(
        admin_id = %admin.id,
        admin = %admin.username,
        changed = ?before.changed_fields(&SettingsView::from(&policy)),
        "security header settings saved"
    );
    inertia::flash(STATUS_FLASH, trans("admin.security_headers.saved", &[]).await?)?;
    Ok(Redirect::back())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security_headers::domain::hsts::HstsSetting;

    #[test]
    fn only_the_fields_that_moved_are_named() {
        let before = SettingsView::from(&HeaderPolicy::conservative());
        let hsts = HstsSetting::from_stored(true, 86_400, false, false);
        let after = SettingsView::from(&HeaderPolicy::new(false, true, true, true, hsts));
        assert_eq!(before.changed_fields(&after), ["frame", "hsts_enabled", "hsts_max_age"]);
        assert!(before.changed_fields(&before).is_empty());
    }
}
