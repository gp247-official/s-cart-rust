//! Changing the SEO of one content. Texts are written at once; whether search engines may show the page is agreed to first.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-seo-write

use gp247_core::admin_shell::application::admin_locale::active_languages;
use gp247_front::seo::application::content_edit::{Edited, SeoEdit, edit_content_seo};
use gp247_front::seo::application::content_meta::{SeoPanelInput, SeoRule, review};
use gp247_front::seo::application::content_view::content_seo;
use serde_json::{Value, json};

use super::Told;
use super::seo::KINDS;
use crate::plugin_mcp_server::application::caller::Caller;
use crate::plugin_mcp_server::application::confirmations::Change;
use crate::plugin_mcp_server::application::plain::plain;
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};

/// Longest texts.
pub const TITLE_MAX: usize = 255;
pub const TEXT_MAX: usize = 500;

/// What decides whether search engines show the page in language `lang`.
fn visibility(seo: &SeoPanelInput, lang: &str) -> Value {
    json!({
        "noindex": seo.noindex,
        "nofollow": seo.nofollow,
        "canonical": seo.desc.get(lang).map(|text| text.canonical.trim()).unwrap_or_default(),
    })
}

/// The texts `edit` names, as `seo` has them.
fn texts(seo: &SeoPanelInput, edit: &SeoEdit) -> Value {
    let text = seo.desc.get(&edit.lang).cloned().unwrap_or_default();
    let mut told = json!({});
    if edit.title.is_some() {
        told["title"] = json!(plain(&text.title, TITLE_MAX));
    }
    if edit.description.is_some() {
        told["description"] = json!(plain(&text.description, TEXT_MAX));
    }
    told
}

/// The fields of `one` and `other`.
fn merged(mut one: Value, other: Value) -> Value {
    if let (Value::Object(all), Value::Object(more)) = (&mut one, other) {
        all.extend(more);
    }
    one
}

/// Why `after` cannot be saved, in words.
fn refused(after: &SeoPanelInput, languages: &[String]) -> Option<Refusal> {
    let problems = review(after, languages).err()?;
    let told: Vec<String> = problems
        .into_iter()
        .map(|problem| {
            let name = problem.field.rsplit('.').next().unwrap_or_default().to_owned();
            match problem.rule {
                SeoRule::TooLong { max } => format!("{name} must have at most {max} characters."),
                SeoRule::NotWebUrl => format!("{name} must be an absolute http or https address."),
            }
        })
        .collect();
    Some(Refusal(told.join(" ")))
}

/// Changes the SEO of one content: what is not sent stays as it is.
///
/// # Errors
///
/// A parameter that cannot be meant, no such content, no right on its screen, a code that does not confirm the change; database
/// failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-seo-write
pub async fn update(caller: &Caller, sent: &Arguments) -> Told {
    let kind = sent
        .choice("type", &KINDS)?
        .ok_or_else(|| Refusal("type is required.".to_owned()))?;
    let id = sent.needed("id", 64)?;
    if !caller.may_open(kind, true).await? {
        return Err(Refusal("Not allowed.".to_owned()).into());
    }
    let languages: Vec<String> = active_languages()
        .await?
        .into_iter()
        .map(|language| language.code)
        .collect();
    let lang = match sent.text("lang", 10)? {
        Some(lang) => lang,
        None => languages.first().cloned().unwrap_or_default(),
    };
    if !languages.contains(&lang) {
        return Err(Refusal(format!("lang must be one of: {}.", languages.join(", "))).into());
    }
    let edit = SeoEdit {
        lang: lang.clone(),
        title: sent.cleared("title", TITLE_MAX)?,
        description: sent.cleared("description", TEXT_MAX)?,
        canonical: sent.cleared("canonical", TEXT_MAX)?,
        noindex: sent.choose("noindex")?,
        nofollow: sent.choose("nofollow")?,
    };
    if edit.is_empty() {
        return Err(
            Refusal("Send at least one of title, description, canonical, noindex, nofollow.".to_owned()).into(),
        );
    }
    let only = caller.only_store();
    let found = content_seo(kind, &id, &languages).await?;
    let Some(seo) = found.filter(|seo| only.as_ref().is_none_or(|store| store.as_str() == seo.store_id)) else {
        return Err(Refusal::not_found().into());
    };
    let after = edit.applied(&seo.own);
    if let Some(why) = refused(&after, &languages) {
        return Err(why.into());
    }
    let (before, then) = (visibility(&seo.own, &lang), visibility(&after, &lang));
    if before != then {
        let (old, new) = (texts(&seo.own, &edit), texts(&after, &edit));
        let change = Change {
            tool: "update_seo",
            // WHY what it has: the user agreed to this change of this page, not to the same words on one that was hidden since.
            terms: json!({
                "type": kind, "id": id, "lang": lang, "title": edit.title, "description": edit.description,
                "canonical": edit.canonical, "noindex": edit.noindex, "nofollow": edit.nofollow, "before": before,
            }),
            preview: json!({
                "type": kind, "id": id, "lang": lang,
                "before": merged(before.clone(), old), "after": merged(then, new),
            }),
            caller,
        };
        if let Some(preview) = change.confirmed(sent).await? {
            return Ok(preview);
        }
    }
    // WHY again under a lock: a page somebody hid since must not come back because its title was typed.
    let expected = |now: &SeoPanelInput| visibility(now, &lang) == before;
    match edit_content_seo(kind, &id, &languages, &edit, expected).await? {
        Edited::Saved => Ok(json!({ "applied": true, "type": kind, "id": id, "lang": lang })),
        Edited::Gone => Err(Refusal::not_found().into()),
        Edited::Refused => Err(Refusal(
            "The SEO of this content was changed in the meantime. Nothing was changed now. Read it with get_seo and try again.".to_owned(),
        )
        .into()),
    }
}
