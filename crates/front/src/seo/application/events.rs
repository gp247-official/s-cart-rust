//! The event content writers dispatch so SEO follows a content's life (ADR-seo-url-lifecycle-events): dispatched
//! inside the write transaction, delivered after the commit, handled on the queue — a failure there never breaks
//! the save.
// @aidlc-unit seo
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-story US-SEO-indexnow
// @aidlc-adr ADR-seo-url-lifecycle-events

use laravel::event::Event;
use laravel::queue::Queueable;

/// A content with a public address was saved or deleted.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
#[derive(Debug, Clone, Event, Queueable)]
pub struct SeoContentChanged {
    /// Content type key (`product`, `page`).
    pub content_type: String,
    /// Content id.
    pub id: String,
    /// Store owning the content.
    pub store: String,
    /// Alias before the save, when the content existed.
    pub old_alias: Option<String>,
    /// Alias now (of the deleted content, when `deleted`).
    pub alias: String,
    /// Whether the content is active (search engines may be told about it).
    pub active: bool,
    /// The content was deleted.
    pub deleted: bool,
}

impl SeoContentChanged {
    /// A content saved under `alias` (previously `old_alias`).
    pub fn saved(
        content_type: &str,
        id: &str,
        store: &str,
        old_alias: Option<&str>,
        alias: &str,
        active: bool,
    ) -> Self {
        Self {
            content_type: content_type.to_string(),
            id: id.to_string(),
            store: store.to_string(),
            old_alias: old_alias.map(str::to_string),
            alias: alias.to_string(),
            active,
            deleted: false,
        }
    }

    /// A content deleted; it lived at `alias`.
    pub fn deleted(content_type: &str, id: &str, store: &str, alias: &str) -> Self {
        Self {
            content_type: content_type.to_string(),
            id: id.to_string(),
            store: store.to_string(),
            old_alias: None,
            alias: alias.to_string(),
            active: false,
            deleted: true,
        }
    }
}
