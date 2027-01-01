//! Changing a part of the SEO of a content outside its edit screen: what is not named stays as it is.
// @aidlc-unit seo
// @aidlc-story US-plugin-mcp-server-seo-write
// @aidlc-story US-SEO-content-meta

use laravel::db::{self, col};

use super::content_meta::{SeoPanelInput, changed, panel, review, save};
use super::events::SeoContentChanged;
use super::registry::registry;

/// What changes: a field that is none stays, a blank text clears.
///
/// AI-DLC: unit seo · story US-plugin-mcp-server-seo-write
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeoEdit {
    /// Language of the texts.
    pub lang: String,
    /// SEO title.
    pub title: Option<String>,
    /// SEO description.
    pub description: Option<String>,
    /// Canonical URL.
    pub canonical: Option<String>,
    /// Keep out of search results.
    pub noindex: Option<bool>,
    /// Do not follow links.
    pub nofollow: Option<bool>,
}

impl SeoEdit {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.description.is_none()
            && self.canonical.is_none()
            && self.noindex.is_none()
            && self.nofollow.is_none()
    }

    /// `seo` with the change.
    ///
    /// AI-DLC: unit seo · story US-plugin-mcp-server-seo-write
    pub fn applied(&self, seo: &SeoPanelInput) -> SeoPanelInput {
        let mut after = seo.clone();
        let text = after.desc.entry(self.lang.clone()).or_default();
        for (field, new) in [
            (&mut text.title, &self.title),
            (&mut text.description, &self.description),
            (&mut text.canonical, &self.canonical),
        ] {
            if let Some(new) = new {
                field.clone_from(new);
            }
        }
        after.noindex = self.noindex.unwrap_or(seo.noindex);
        after.nofollow = self.nofollow.unwrap_or(seo.nofollow);
        after
    }
}

/// What came of an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edited {
    /// It is saved.
    Saved,
    /// There is no such content.
    Gone,
    /// It is no longer what it was expected to be.
    Refused,
}

/// A content as it is found.
#[derive(Debug, db::FromRow)]
struct Found {
    alias: String,
    store_id: String,
    status: i32,
}

/// Makes `edit` on content `id` of `content_type` if `expected` agrees with what it has now, and lets whoever
/// follows the content know: the sitemap, the search engines. The content is held meanwhile, so two edits at once both count.
///
/// # Errors
///
/// Database or queue failures (nothing is saved then).
///
/// AI-DLC: unit seo · story US-plugin-mcp-server-seo-write
pub async fn edit_content_seo(
    content_type: &str,
    id: &str,
    languages: &[String],
    edit: &SeoEdit,
    expected: impl Fn(&SeoPanelInput) -> bool + Send + Sync,
) -> laravel::Result<Edited> {
    let Some(source) = registry()
        .await
        .content_type(content_type)
        .and_then(|kind| kind.source.clone())
    else {
        return Ok(Edited::Gone);
    };
    let expected = &expected;
    let edited = db::transaction(async |_| {
        let found: Option<Found> = db::table(source.table)
            .select(["alias", "store_id"])
            .add_select([db::raw!("status::int4").alias("status")])
            .filter(col("id").eq(id))
            .lock_for_update()
            .first()
            .await?;
        let Some(found) = found else {
            return Ok(Edited::Gone);
        };
        let now = panel(content_type, Some(id), languages).await?.values;
        let then = edit.applied(&now);
        let Some(values) = review(&then, languages).ok().filter(|_| expected(&now)) else {
            return Ok(Edited::Refused);
        };
        save(content_type, id, &values).await?;
        let (alias, active) = (found.alias.as_str(), found.status == 1);
        SeoContentChanged::saved(content_type, id, &found.store_id, Some(alias), alias, active)
            .dispatch()
            .await?;
        Ok(Edited::Saved)
    })
    .await?;
    if edited == Edited::Saved {
        changed().await;
    }
    Ok(edited)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_named_stays_and_a_blank_clears() {
        let mut seo = SeoPanelInput {
            noindex: true,
            og_image: "a.png".into(),
            ..SeoPanelInput::default()
        };
        let text = seo.desc.entry("en".into()).or_default();
        (text.title, text.description) = ("Old".into(), "Kept".into());
        let edit = SeoEdit {
            lang: "en".into(),
            title: Some(String::new()),
            canonical: Some("https://shop.example/a".into()),
            nofollow: Some(true),
            ..SeoEdit::default()
        };
        let after = edit.applied(&seo);
        assert!(after.noindex && after.nofollow && after.og_image == "a.png");
        let text = &after.desc["en"];
        assert_eq!((text.title.as_str(), text.description.as_str()), ("", "Kept"));
        assert_eq!(text.canonical, "https://shop.example/a");
        assert!(SeoEdit::default().is_empty() && !edit.is_empty());
    }
}
