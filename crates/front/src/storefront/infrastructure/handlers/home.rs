//! F01 home page: the store's banners and layout blocks; crates add block data (the shop's new products).
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-story US-SEO-001
// @aidlc-adr ADR-storefront-screen-context-contributors

use laravel::http::Response;
use laravel::prelude::Session;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::frontend_template_dev::application::render::render_screen;
use crate::frontend_template_dev::domain::common_context::CommonContext;
use crate::frontend_template_dev::domain::screen::ScreenId;
use crate::seo::application::head::{SeoHead, SeoPage, head};
use crate::storefront::application::context::prepare_page;

/// Context of the home screen (data map F01).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Debug, Serialize)]
pub struct HomeContext {
    /// Common variables.
    #[serde(flatten)]
    pub common: CommonContext,
    /// Page title (the store name).
    pub title: String,
    /// Meta keywords.
    pub keyword: String,
    /// Meta description.
    pub description: String,
    /// Store id.
    #[serde(rename = "storeId")]
    pub store_id: String,
    /// Home content of PHP's `contentHome`; layout blocks carry it in Rust.
    #[serde(rename = "contentHome")]
    pub content_home: Option<String>,
    /// Layout page of the screen.
    pub layout_page: &'static str,
    /// Data of the blocks on the page.
    pub block_data: Map<String, Value>,
    /// Head of the page.
    pub seo: SeoHead,
}

/// Renders the home page of the current store.
///
/// # Errors
///
/// Database failures of the store's content.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn show(session: Session) -> laravel::Result<Response> {
    let page = prepare_page(ScreenId::Home, &session).await?;
    let profile = &page.content.profile;
    let seo = head(
        &page,
        SeoPage {
            localized: false,
            description: Some(profile.description.clone()),
            keyword: Some(profile.keyword.clone()),
            ..SeoPage::new("front.home", laravel::url::to("/"), profile.name.clone())
        },
    )
    .await;
    let context = HomeContext {
        seo,
        title: profile.name.clone(),
        keyword: profile.keyword.clone(),
        description: profile.description.clone(),
        store_id: page.store.as_str().to_string(),
        content_home: None,
        layout_page: ScreenId::Home.layout_page().unwrap_or("front_home"),
        block_data: page.block_data,
        common: page.common,
    };
    render_screen(ScreenId::Home, context, page.render).await
}
