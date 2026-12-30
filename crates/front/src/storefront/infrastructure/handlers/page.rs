//! `GET /{alias}`: the storefront's root dispatcher (ADR-seo-url-scheme) — sitemap child files
//! (`sitemap-…xml`), the IndexNow key file (`<32 hex>.txt`) and, for everything else, the F02 CMS page of the store
//! (`/{alias}.html` once the suffix is removed by the SEO middleware).
// @aidlc-unit seo
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-006
// @aidlc-adr ADR-seo-url-scheme

use laravel::http::Response;
use laravel::prelude::*;
use serde::Serialize;

use super::not_found::not_found;
use crate::frontend_template_dev::application::render::render_screen;
use crate::frontend_template_dev::domain::common_context::CommonContext;
use crate::frontend_template_dev::domain::screen::ScreenId;
use crate::seo::application::head::{SeoHead, SeoPage, absolute, head};
use crate::seo::domain::jsonld::Crumb;
use crate::storefront::application::cms::{self, StorePage};
use crate::storefront::application::context::{prepare_page, translate};
use crate::storefront::domain::rich_content::clean;
use crate::storefront::infrastructure::routes::page_url;

/// A CMS page as the data map gives it.
///
/// AI-DLC: unit seo · story US-SEO-002
#[derive(Debug, Serialize)]
pub struct PageView {
    /// Title.
    pub title: String,
    /// Alias.
    pub alias: String,
    /// Public URL.
    pub url: String,
    /// Image URL.
    pub image_url: String,
    /// Description.
    pub description: String,
    /// Keywords.
    pub keyword: String,
    /// Content, safe to print.
    pub content_html: String,
}

/// A breadcrumb step.
#[derive(Debug, Serialize)]
pub struct Breadcrumb {
    /// Label.
    pub title: String,
    /// URL (empty for the current page).
    pub url: String,
}

/// Context of the page screen (data map F02).
///
/// AI-DLC: unit seo · story US-SEO-002
#[derive(Debug, Serialize)]
pub struct PageContext {
    /// Common variables.
    #[serde(flatten)]
    pub common: CommonContext,
    /// Page title.
    pub title: String,
    /// Meta description.
    pub description: String,
    /// Meta keywords.
    pub keyword: String,
    /// The page.
    pub page: PageView,
    /// Layout page of the screen.
    pub layout_page: &'static str,
    /// Navigation trail.
    pub breadcrumbs: Vec<Breadcrumb>,
    /// Open Graph image URL.
    pub og_image: Option<String>,
    /// Head of the page.
    pub seo: SeoHead,
}

/// Serves `/{alias}`: a sitemap child file, the IndexNow key file or a CMS page; anything else is not found.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-002
pub async fn show(Params(alias): Params<String>, session: Session) -> laravel::Result<Response> {
    if let Some(response) = crate::seo::infrastructure::handlers::root::special(&alias).await? {
        return Ok(response);
    }
    let prepared = prepare_page(ScreenId::PageDetail, &session).await?;
    let Some(record) = cms::page_by_alias(&prepared.store, &alias, prepared.locale.as_str()).await? else {
        return not_found(&session).await;
    };
    let url = page_url(&record.alias).unwrap_or_default();
    let public_url = crate::seo::application::urls::storefront_url(&url, true);
    let home_label = translate(&prepared.locale, "front.home").await;
    let home = laravel::url::to("/");
    let image = absolute(&record.image);
    let seo = head(
        &prepared,
        SeoPage {
            suffixed: true,
            description: Some(record.description.clone()),
            keyword: Some(record.keyword.clone()),
            image: image.clone(),
            subject: Some(("page".to_string(), record.id.clone())),
            breadcrumbs: vec![
                Crumb {
                    name: home_label.clone(),
                    url: Some(home.clone()),
                },
                Crumb {
                    name: record.title.clone(),
                    url: None,
                },
            ],
            ..SeoPage::new("front.page.detail", url, record.title.clone())
        },
    )
    .await;
    let context = page_context(prepared.common, record, public_url, image, home_label, home, seo);
    render_screen(ScreenId::PageDetail, context, prepared.render).await
}

/// The screen context of `record`.
fn page_context(
    common: CommonContext,
    record: StorePage,
    url: String,
    image: Option<String>,
    home_label: String,
    home: String,
    seo: SeoHead,
) -> PageContext {
    PageContext {
        common,
        title: seo.title.clone(),
        description: seo.description.clone().unwrap_or_default(),
        keyword: seo.keywords.clone().unwrap_or_default(),
        breadcrumbs: vec![
            Breadcrumb {
                title: home_label,
                url: home,
            },
            Breadcrumb {
                title: record.title.clone(),
                url: String::new(),
            },
        ],
        og_image: image.clone(),
        layout_page: ScreenId::PageDetail.layout_page().unwrap_or("front_page_detail"),
        page: PageView {
            title: record.title,
            alias: record.alias,
            url,
            image_url: image.unwrap_or_default(),
            description: record.description,
            keyword: record.keyword,
            content_html: clean(&record.content),
        },
        seo,
    }
}
