//! The SEO panel as an edit form posts it (ADR-seo-admin-panel-integration): any admin screen of a content with a
//! public address nests this input under `seo` and hands it to its write service.
// @aidlc-unit seo
// @aidlc-story US-SEO-content-meta
// @aidlc-story US-SEO-content-index-control
// @aidlc-adr ADR-seo-admin-panel-integration

use crate::seo::application::content_meta::{SeoPanelInput, SeoPanelText};

/// One language of the panel.
#[laravel::input]
pub struct SeoTextForm {
    #[validate(max_length(10))]
    lang: String,
    #[serde(default)]
    #[validate(max_length(2000))]
    title: Option<String>,
    #[serde(default)]
    #[validate(max_length(4000))]
    description: Option<String>,
    #[serde(default)]
    #[validate(max_length(2000))]
    canonical: Option<String>,
}

/// The panel.
///
/// AI-DLC: unit seo · story US-SEO-content-meta
#[laravel::input]
pub struct SeoPanelForm {
    #[serde(default)]
    noindex: Option<bool>,
    #[serde(default)]
    nofollow: Option<bool>,
    #[serde(default)]
    #[validate(max_length(1000))]
    og_image: Option<String>,
    #[serde(default)]
    #[validate(max_items(50))]
    desc: Vec<SeoTextForm>,
}

impl SeoPanelForm {
    /// The service input.
    ///
    /// AI-DLC: unit seo · story US-SEO-content-meta
    pub fn input(&self) -> SeoPanelInput {
        SeoPanelInput {
            noindex: self.noindex.unwrap_or(false),
            nofollow: self.nofollow.unwrap_or(false),
            og_image: self.og_image.clone().unwrap_or_default(),
            desc: self
                .desc
                .iter()
                .map(|text| {
                    (
                        text.lang.clone(),
                        SeoPanelText {
                            title: text.title.clone().unwrap_or_default(),
                            description: text.description.clone().unwrap_or_default(),
                            canonical: text.canonical.clone().unwrap_or_default(),
                        },
                    )
                })
                .collect(),
        }
    }
}
