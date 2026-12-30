//! The one call every storefront handler makes before rendering: the common screen context of the current store
//! and language, plus what other crates contribute, and the render request (locale, CSRF token, display currency).
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-adr ADR-storefront-screen-context-contributors

use std::collections::BTreeMap;

use gp247_core::admin_shell::domain::admin_locale::choose_locale;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::compat_foundation::infrastructure::translations::{CoreTranslations, set_current_locale};
use gp247_core::kernel::{Locale, StoreId};
use laravel::prelude::Session;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::cms::{self, StoreContent, StoreLanguage};
use super::contributors::{Contribution, ContributionInput, LockedContributors, merge};
use super::visitor::current_visitor;
use crate::frontend_template_dev::application::render::RenderRequest;
use crate::frontend_template_dev::domain::common_context::{
    BannerItem, CommonContext, CustomerSummary, FlashMessage, LanguageItem, LinkItem, StoreInfo,
};
use crate::frontend_template_dev::domain::form_state::FormState;
use crate::frontend_template_dev::domain::screen::ScreenId;
use crate::storefront::infrastructure::routes::locale_url;

/// Session key of the chosen language (shared with the admin, as in PHP).
pub const LOCALE_SESSION_KEY: &str = "locale";
/// Session key of the messages shown once on the next storefront page.
pub const FLASH_SESSION_KEY: &str = "gp247_storefront_flash";
/// Session key of the refused form shown once on the next storefront page.
pub const FORM_SESSION_KEY: &str = "gp247_storefront_form";

/// Everything a storefront handler needs to render a screen.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub struct PreparedPage {
    /// Store of the request.
    pub store: StoreId,
    /// Language of the page.
    pub locale: Locale,
    /// Common variables; flatten into the screen context.
    pub common: CommonContext,
    /// `block_data` of the screen context.
    pub block_data: Map<String, Value>,
    /// Render request with the CSRF token, locale and display currency.
    pub render: RenderRequest,
    /// The store's own content (profile, banners, links).
    pub content: StoreContent,
}

/// A message shown once on the next storefront page.
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flash {
    /// `success`, `error`, `warning` or `info`.
    pub kind: String,
    /// Translated text.
    pub text: String,
}

/// Keeps `text` for the next storefront page.
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub fn flash(session: &Session, kind: &str, text: impl Into<String>) {
    let mut messages: Vec<Flash> = session.get(FLASH_SESSION_KEY).unwrap_or_default();
    messages.push(Flash {
        kind: kind.to_string(),
        text: text.into(),
    });
    session.put(FLASH_SESSION_KEY, messages);
}

/// Keeps the refused form `form` for the next storefront page (`form` of the data map).
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub fn keep_form(session: &Session, form: &FormState) {
    session.put(FORM_SESSION_KEY, form);
}

/// The language of the page: the session's choice when it is active, else the store's, else the first active one;
/// bound to the request so `t()` and the readers use it.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub fn choose_page_locale(session: &Session, store_default: &str, languages: &[StoreLanguage]) -> Locale {
    let offered: Vec<&str> = languages.iter().map(|language| language.code.as_str()).collect();
    // WHY: a language in the URL (`/vi/…`, GP247_SEO_LANG) names the page itself, so it wins over the session.
    let chosen: Option<String> = crate::seo::application::head::current_request()
        .url_locale
        .filter(|code| offered.contains(&code.as_str()))
        .or_else(|| session.get(LOCALE_SESSION_KEY));
    let locale = choose_locale(chosen.as_deref(), Some(store_default), &offered);
    set_current_locale(&locale);
    locale
}

/// Builds the common context of `screen` for the current store.
///
/// # Errors
///
/// Database failures of the store's own content (contributor failures are logged and skipped).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn prepare_page(screen: ScreenId, session: &Session) -> laravel::Result<PreparedPage> {
    let store = current_store().unwrap_or_else(StoreId::root);
    let languages = cms::languages().await.unwrap_or_else(|error| {
        tracing::warn!(%error, "storefront languages unavailable; using the fallback language");
        Vec::new()
    });
    let default_language = cms::store_language(&store).await?;
    let locale = choose_page_locale(session, &default_language, &languages);
    let content = cms::store_content(&store, &locale).await?;
    let contributed = contributions(ContributionInput {
        store: store.clone(),
        locale: locale.clone(),
        screen,
        session: session.clone(),
    })
    .await;
    let translations = laravel::resolve::<CoreTranslations>()
        .await
        .ok()
        .map(|store| store.snapshot());
    let label = |text: &str| match &translations {
        Some(catalog) => catalog.translate(&locale, text, Some(text), &[]),
        None => text.to_string(),
    };
    let mut common = CommonContext {
        store: store_info(&content, &locale),
        languages: languages
            .iter()
            .map(|language| LanguageItem {
                code: language.code.clone(),
                name: language.name.clone(),
                icon_url: language.icon.clone(),
                url: locale_url(&language.code),
                is_current: language.code == locale.as_str(),
            })
            .collect(),
        links: content
            .links
            .iter()
            .map(|link| LinkItem {
                title: label(&link.name),
                url: link.url.clone(),
                target: link.target.clone(),
                group: link.group.clone(),
            })
            .collect(),
        banners: content
            .banners
            .iter()
            .map(|banner| BannerItem {
                title: banner.name.clone(),
                image_url: banner.image.clone(),
                url: banner.url.clone(),
                target: banner.target.clone(),
                kind: banner.kind.clone(),
            })
            .collect(),
        flash_messages: session
            .pull::<Vec<Flash>>(FLASH_SESSION_KEY)
            .unwrap_or_default()
            .into_iter()
            .map(|message| FlashMessage {
                kind: message.kind,
                text: message.text,
            })
            .collect(),
        is_rtl: languages
            .iter()
            .any(|language| language.code == locale.as_str() && language.rtl),
        features: BTreeMap::new(),
        ..CommonContext::default()
    };
    let mut render = RenderRequest::new()
        .with_csrf_token(session.token())
        .with_locale(locale.clone())
        // WHY: extension hook partials read who is signed in and refused forms (ADR-plugin-manager-bundled-plugin-ui-surfaces).
        .with_session(session.clone());
    if let Some(choice) = contributed.currency {
        render = render.with_currency(choice.currency);
        common.currency = choice.item;
        common.currencies = choice.choices;
    }
    common.categories_tree = contributed.categories_tree;
    common.brands = contributed.brands;
    common.cart_summary = contributed.cart_summary;
    common.wishlist_summary = contributed.wishlist_summary;
    common.compare_summary = contributed.compare_summary;
    common.features.extend(contributed.features);
    common.commerce_events = contributed.commerce_events;
    if let Some(visitor) = current_visitor() {
        common.is_logged_in = true;
        common.customer = Some(CustomerSummary {
            name: visitor.name,
            email: visitor.email,
        });
    }
    common.form = session.pull::<FormState>(FORM_SESSION_KEY).unwrap_or_default();
    Ok(PreparedPage {
        store,
        locale,
        common,
        block_data: contributed.block_data,
        render,
        content,
    })
}

/// Binds the language of the page to a request that answers without rendering one (a form), and returns it.
///
/// # Errors
///
/// Database failures of the store's own language.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn page_locale(session: &Session) -> laravel::Result<Locale> {
    let store = current_store().unwrap_or_else(StoreId::root);
    let languages = cms::languages().await.unwrap_or_default();
    let default_language = cms::store_language(&store).await?;
    Ok(choose_page_locale(session, &default_language, &languages))
}

/// `key` translated into `locale` (the key itself when no translation is loaded).
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn translate(locale: &Locale, key: &str) -> String {
    match laravel::resolve::<CoreTranslations>().await {
        Ok(store) => store.snapshot().translate(locale, key, Some(key), &[]),
        Err(_) => key.to_string(),
    }
}

/// Store info of the data map.
fn store_info(content: &StoreContent, locale: &Locale) -> StoreInfo {
    let profile = &content.profile;
    StoreInfo {
        id: profile.id.clone(),
        name: profile.name.clone(),
        title: profile.name.clone(),
        description: profile.description.clone(),
        logo_url: profile.logo.clone(),
        icon_url: profile.icon.clone(),
        email: profile.email.clone(),
        phone: profile.phone.clone(),
        address: profile.address.clone(),
        locale: locale.as_str().to_string(),
    }
}

/// What the registered contributors add, in registration order.
async fn contributions(input: ContributionInput) -> Contribution {
    let mut total = Contribution::default();
    let Ok(contributors) = laravel::resolve::<LockedContributors>().await else {
        return total;
    };
    // WHY in order, not spawned: contributors read request context (store, locale) bound to this task.
    for contributor in contributors.0.iter() {
        match contributor.contribute(input.clone()).await {
            Ok(contribution) => merge(&mut total, contribution),
            Err(error) => tracing::warn!(%error, "a storefront contributor failed; the page renders without it"),
        }
    }
    total
}
