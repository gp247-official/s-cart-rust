//! The reCAPTCHA v2 checkbox: the widget a form shows and the check of the visitor's answer with Google. A check
//! that cannot complete (network error, timeout, unexpected answer, missing secret) never passes: the form shows its
//! captcha error instead of letting a bot through while Google is unreachable.
// @aidlc-unit plugin-manager
// @aidlc-story US-google-captcha-secret-at-rest
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-plugin-manager-bundled-google-captcha

use std::time::Duration;

use gp247_core::plugin_manager::application::capabilities::{CaptchaProvider, CaptchaWidget};
use gp247_core::plugin_manager::application::kinds::KindFuture;
use laravel::http::client::Client;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::time::ExactDuration;
use serde::Deserialize;

use crate::config::{Keys, keys};

/// Google's verification endpoint (a constant: no setting can point the request elsewhere).
pub const VERIFY_URL: &str = "https://www.google.com/recaptcha/api/siteverify";
/// Script that draws the widget.
pub const SCRIPT_URL: &str = "https://www.google.com/recaptcha/api.js";
/// Field Google's widget adds to the form.
pub const FIELD: &str = "g-recaptcha-response";
/// Longest wait for Google's answer, in milliseconds.
pub const DEFAULT_TIMEOUT_MS: u64 = 5000;
/// Longest answer token accepted (Google's are a few hundred characters).
const MAX_RESPONSE_CHARS: usize = 4096;

/// Markup of the widget for `site_key`, escaped for an HTML attribute.
///
/// AI-DLC: unit plugin-manager · story US-storefront-interaction-endpoints
pub fn widget_markup(site_key: &str) -> String {
    format!(
        r#"<div class="g-recaptcha" data-sitekey="{}"></div><script src="{SCRIPT_URL}" async defer></script>"#,
        escape_attribute(site_key)
    )
}

/// `text` escaped for a double-quoted HTML attribute.
fn escape_attribute(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// What Google answers.
#[derive(Debug, Deserialize)]
struct Verdict {
    success: bool,
}

/// Whether Google's answer `body` says the challenge was solved; anything else is a refusal.
///
/// AI-DLC: unit plugin-manager · story US-storefront-interaction-endpoints
pub fn solved(body: &str) -> bool {
    serde_json::from_str::<Verdict>(body).is_ok_and(|verdict| verdict.success)
}

/// The reCAPTCHA v2 provider; its keys are read from the shared configuration on each use, so a change in the admin
/// takes effect without a restart.
///
/// AI-DLC: unit plugin-manager · story US-google-captcha-secret-at-rest
#[derive(Debug, Clone)]
pub struct RecaptchaV2 {
    timeout: Duration,
}

impl RecaptchaV2 {
    /// A provider waiting at most `timeout` for Google.
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// Asks Google whether `response` solves the challenge for `secret`.
    async fn check(&self, secret: &str, response: &str) -> bool {
        let outcome = Client::new()
            // WHY: the endpoint is a constant and redirects are not followed (NFR-SEC-external-service-calls).
            .configure_transport(|transport| transport.redirect(Policy::none()))
            .timeout(ExactDuration::from(self.timeout))
            .post(VERIFY_URL)
            .accept_json()
            .form([("secret", secret), ("response", response)])
            .await;
        match outcome {
            Ok(answer) if answer.successful() => {
                let passed = solved(&answer.text());
                if !passed {
                    tracing::info!("reCAPTCHA refused an answer");
                }
                passed
            }
            Ok(answer) => {
                tracing::warn!(status = %answer.status(), "reCAPTCHA verification answered with an error; refused");
                false
            }
            Err(error) => {
                tracing::warn!(%error, "reCAPTCHA verification could not complete; refused");
                false
            }
        }
    }
}

impl CaptchaProvider for RecaptchaV2 {
    fn widget<'a>(&'a self, page: &'a str) -> KindFuture<'a, Option<CaptchaWidget>> {
        Box::pin(async move {
            let Keys { site, secret } = match keys().await {
                Ok(found) => found,
                Err(error) => {
                    // WHY error: the store chose this captcha, and its form now stays open (ADR rule: a check
                    // nobody could pass would close the form to everyone); the operator must see it.
                    tracing::error!(%error, page, "reCAPTCHA keys unreadable; the form is not guarded");
                    return None;
                }
            };
            if site.is_empty() || secret.is_empty() {
                tracing::error!(
                    page,
                    "reCAPTCHA has no site key or readable secret; the form is not guarded"
                );
                return None;
            }
            Some(CaptchaWidget {
                html: widget_markup(&site),
                field: FIELD.to_string(),
            })
        })
    }

    fn verify<'a>(&'a self, response: &'a str, _ip: Option<&'a str>) -> KindFuture<'a, bool> {
        Box::pin(async move {
            let response = response.trim();
            if response.is_empty() || response.chars().count() > MAX_RESPONSE_CHARS {
                return false;
            }
            match keys().await {
                // WHY no remote IP: as S-Cart PHP; Google already sees the visitor through the widget.
                Ok(Keys { secret, .. }) if !secret.is_empty() => self.check(&secret, response).await,
                Ok(_) => {
                    tracing::warn!("reCAPTCHA has no secret; answer refused");
                    false
                }
                Err(error) => {
                    tracing::warn!(%error, "reCAPTCHA keys unreadable; answer refused");
                    false
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widget_escapes_the_site_key() {
        let html = widget_markup(r#"key"><script>alert(1)</script>"#);
        assert!(html.starts_with(r#"<div class="g-recaptcha" data-sitekey="key&quot;&gt;&lt;script&gt;"#));
        assert!(html.ends_with(r#"<script src="https://www.google.com/recaptcha/api.js" async defer></script>"#));
        assert_eq!(html.matches("<script").count(), 1);
    }

    #[test]
    fn only_a_successful_verdict_passes() {
        assert!(solved(r#"{"success":true,"hostname":"shop.test"}"#));
        assert!(!solved(r#"{"success":false,"error-codes":["invalid-input-response"]}"#));
        assert!(!solved(r#"{"success":"true"}"#));
        assert!(!solved("<html>"));
        assert!(!solved(""));
    }
}
