//! The captcha of a storefront form: which pages the store guards, the widget the provider draws and the check of the
//! answer. A page is guarded only when the chosen provider runs for the store and has a widget to show — a check
//! nobody could pass would close the form to everyone.
// @aidlc-unit storefront
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-checkout-account-php-deviations

use std::collections::BTreeMap;
use std::sync::Arc;

use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use gp247_core::plugin_manager::application::capabilities::{
    CapabilityRegistry, CaptchaCapability, CaptchaProvider, CaptchaWidget,
};

use crate::compat_foundation::application::settings::{effective, is_on};

/// Register form.
pub const REGISTER: &str = "register";
/// Forgotten password form.
pub const FORGOT: &str = "forgot";
/// Confirmation page of an order.
pub const CHECKOUT: &str = "checkout";
/// Review form of a product (the plugin with reviews draws it).
pub const REVIEW: &str = "review";

/// The captcha guarding one form.
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub struct FormCaptcha {
    provider: Arc<dyn CaptchaProvider>,
    widget: CaptchaWidget,
}

impl FormCaptcha {
    /// Markup of the widget, written by the provider.
    pub fn html(&self) -> &str {
        &self.widget.html
    }

    /// Name of the field the widget adds to the form.
    pub fn field(&self) -> &str {
        &self.widget.field
    }

    /// Whether `answer` passes for the visitor at `ip`; a blank answer never does.
    ///
    /// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
    pub async fn accepts(&self, answer: &str, ip: &str) -> bool {
        !answer.trim().is_empty() && self.provider.verify(answer, Some(ip)).await
    }
}

/// Provider chosen for `page` by the settings `values`, when the store guards it.
fn chosen<'a>(values: &'a BTreeMap<String, String>, page: &str) -> Option<&'a str> {
    if !is_on(values, "captcha_mode") {
        return None;
    }
    let pages: Vec<String> = serde_json::from_str(values.get("captcha_page")?).ok()?;
    if !pages.iter().any(|guarded| guarded == page) {
        return None;
    }
    values
        .get("captcha_method")
        .map(|method| method.trim())
        .filter(|method| !method.is_empty())
}

/// How a form stands with the captcha its store asked for.
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub enum Guard {
    /// The store does not guard it.
    Open,
    /// The store guards it, but the chosen provider does not run or has nothing to show.
    NotRunning,
    /// Guarded.
    By(FormCaptcha),
}

/// The captcha guarding form `page` of `store`, if any.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub async fn captcha_for(store: &StoreId, page: &str) -> laravel::Result<Option<FormCaptcha>> {
    Ok(match guard(store, page).await? {
        Guard::By(captcha) => Some(captcha),
        Guard::Open | Guard::NotRunning => None,
    })
}

/// How form `page` of `store` stands with its captcha.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub async fn guard(store: &StoreId, page: &str) -> laravel::Result<Guard> {
    let values = effective(store).await?;
    let Some(method) = chosen(&values, page) else {
        return Ok(Guard::Open);
    };
    let active = laravel::resolve::<ActiveExtensions>().await?.current().await;
    let registry = laravel::resolve::<CapabilityRegistry<CaptchaCapability>>().await?;
    let Some(registered) = registry
        .providers_for(store, &active)
        .into_iter()
        .find(|provider| provider.id == method)
    else {
        tracing::warn!(method, page, "the chosen captcha does not run; the form is not guarded");
        return Ok(Guard::NotRunning);
    };
    let Some(widget) = registered.provider.widget(page).await else {
        tracing::warn!(
            method,
            page,
            "the chosen captcha has nothing to show; the form is not guarded"
        );
        return Ok(Guard::NotRunning);
    };
    Ok(Guard::By(FormCaptcha {
        provider: registered.provider,
        widget,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(mode: &str, pages: &str, method: &str) -> BTreeMap<String, String> {
        [
            ("captcha_mode", mode),
            ("captcha_page", pages),
            ("captcha_method", method),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
    }

    #[test]
    fn a_page_is_guarded_only_when_switched_on_listed_and_served() {
        let on = values("1", r#"["register"]"#, "GoogleCaptcha");
        assert_eq!(chosen(&on, REGISTER), Some("GoogleCaptcha"));
        assert_eq!(chosen(&on, FORGOT), None);
        assert_eq!(chosen(&values("0", r#"["register"]"#, "GoogleCaptcha"), REGISTER), None);
        assert_eq!(chosen(&values("1", r#"["register"]"#, " "), REGISTER), None);
        assert_eq!(chosen(&values("1", "not json", "GoogleCaptcha"), REGISTER), None);
        assert_eq!(chosen(&BTreeMap::new(), REGISTER), None);
    }
}
