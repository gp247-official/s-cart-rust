//! Dictionary route of the admin client: `GET <admin>/i18n/{locale}/{version}` (ADR-admin-shell-admin-client-i18n).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-admin-client-i18n

use laravel::http::Response;
use laravel::prelude::*;

use crate::admin_shell::application::i18n::dictionary;
use crate::kernel::Locale;

/// `Cache-Control` of a dictionary whose URL names the version it holds: it never changes, keep it a year.
///
/// WHY: `private`, because the route runs in the session group and the response carries `Set-Cookie`; a shared
/// cache must never keep it (it would hand one administrator's session to the next visitor).
const CACHE_CURRENT: &str = "private, max-age=31536000, immutable";
/// `Cache-Control` of a dictionary asked for under another version (old, or newer than this process has
/// loaded yet): serve the texts this process holds, keep nothing.
const CACHE_STALE: &str = "no-cache";

/// Flat `key → text` map of admin labels in `locale`.
///
/// # Errors
///
/// `404` for a malformed locale; the translation store cannot be resolved.
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub async fn show(Params((locale, requested)): Params<(String, String)>) -> laravel::Result<Response> {
    let Ok(locale) = Locale::parse(&locale) else {
        return Err(laravel::abort(404));
    };
    let (texts, loaded) = dictionary(&locale).await?;
    let cache = if requested == loaded.to_string() {
        CACHE_CURRENT
    } else {
        CACHE_STALE
    };
    Ok(Json(texts).with_header("cache-control", cache))
}
