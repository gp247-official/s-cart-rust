//! Registry of page-type tokens the layout block form offers (ADR-front-admin-layout-block-pickers decision 1):
//! each crate declares the tokens its screens emit (front now, shop with its screens, declarative plugins through
//! their manifest) in its provider's `config` step; the list is read-only once the application runs.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-004
// @aidlc-story US-PLG-008
// @aidlc-adr ADR-front-admin-layout-block-pickers

use laravel::config::Config;
use serde::Serialize;

use crate::front_admin::domain::layout::valid_token;

/// A page type offered by the form.
///
/// AI-DLC: unit front-admin · story US-FADM-004
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LayoutPage {
    /// Token the screen emits (`layout_page`).
    pub token: String,
    /// Translation key of its label.
    pub label: String,
    /// Crate or plugin that declared it.
    pub owner: String,
}

/// Page types declared so far, and the declarations refused.
///
/// AI-DLC: unit front-admin · story US-FADM-004
#[derive(Debug, Clone, Default)]
pub struct LayoutPages {
    pages: Vec<LayoutPage>,
    refused: Vec<String>,
}

impl LayoutPages {
    /// Declares page type `token` with label key `label` for `owner`. A malformed token or a token another owner
    /// declared is refused (the application stops at boot).
    pub fn add(&mut self, token: &str, label: &str, owner: &str) -> &mut Self {
        if !valid_token(token) {
            self.refused
                .push(format!("{owner}: page type `{token}` is not a lower-case token"));
        } else if let Some(existing) = self.pages.iter().find(|page| page.token == token) {
            if existing.owner != owner {
                self.refused.push(format!(
                    "{owner}: page type `{token}` is already declared by {}",
                    existing.owner
                ));
            }
        } else {
            self.pages.push(LayoutPage {
                token: token.to_string(),
                label: label.to_string(),
                owner: owner.to_string(),
            });
        }
        self
    }

    /// Declared page types, in declaration order.
    pub fn pages(&self) -> &[LayoutPage] {
        &self.pages
    }

    /// Refused declarations.
    pub fn refused(&self) -> &[String] {
        &self.refused
    }
}

/// Page types of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub fn layout_pages(config: &mut Config) -> &mut LayoutPages {
    if config.get::<LayoutPages>().is_none() {
        config.set(LayoutPages::default());
    }
    config
        .get_mut::<LayoutPages>()
        .expect("layout pages were inserted just above")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_of_another_owner_and_bad_tokens_are_refused() {
        let mut pages = LayoutPages::default();
        pages
            .add("front_home", "a", "front")
            .add("front_home", "a", "front")
            .add("front_home", "b", "plugin")
            .add("Bad-Token", "c", "plugin");
        assert_eq!(pages.pages().len(), 1);
        assert_eq!(pages.refused().len(), 2);
    }
}
