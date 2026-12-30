//! Refuses an upload from outside the site before it is read (US-compat-foundation-form-size-limit).
//!
//! The framework looks for the form token inside a form that proves its origin in no other way, and so receives the whole
//! file of anybody, before the sign-in is checked. Browsers tell the origin in a header, and the admin's own pages send the
//! token in one as well, so an upload with neither is refused at once.
// @aidlc-unit admin-shell
// @aidlc-story US-compat-foundation-form-size-limit

use hmac::{Hmac, KeyInit, Mac};
use laravel::http::{Next, Request, Response, middleware};
use sha1::Sha1;

use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;

/// Admin paths that take files, below the admin prefix.
const UPLOAD_PATHS: [&str; 2] = ["/uploads/file", "/extension/upload"];
/// Cookie, and header, the admin's pages send the form token back in.
const TOKEN_COOKIE: &str = "XSRF-TOKEN";

/// Answers `403` to an upload that proves in no header where it comes from. A false claim costs nothing: the framework then
/// compares the token of the header, or the sign-in is checked, both before the file is read.
///
/// AI-DLC: unit admin-shell · story US-compat-foundation-form-size-limit
#[middleware]
pub async fn upload_origin(request: Request, next: Next) -> laravel::Result<Response> {
    if takes_files(request.path())
        && request.header("sec-fetch-site") != Some("same-origin")
        && !holds_token(&request)
        && request.method().as_str() == "POST"
    {
        laravel::abort!(403);
    }
    Ok(next.run(request).await)
}

/// Whether `path` is an upload of the admin area.
fn takes_files(path: &str) -> bool {
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    path.trim_end_matches('/')
        .strip_prefix(prefix.trim_end_matches('/'))
        .is_some_and(|below| UPLOAD_PATHS.contains(&below))
}

/// Whether a header holds a form token the framework can read. WHY not any header: one it cannot read makes it look for the
/// token inside the form, and so receive the file.
fn holds_token(request: &Request) -> bool {
    if request.header("x-csrf-token").is_some_and(|token| !token.is_empty()) {
        return true;
    }
    let (Some(sealed), Ok(encrypter)) = (request.header("x-xsrf-token"), request.encrypter()) else {
        return false;
    };
    let Ok(opened) = encrypter.decrypt_string(sealed) else {
        return false;
    };
    encrypter.keys().any(|key| {
        opened
            .strip_prefix(&cookie_mark(key))
            .is_some_and(|token| !token.is_empty())
    })
}

/// What the framework (and Laravel PHP) puts before the value of the token cookie, so that no other cookie of the site passes
/// for it.
fn cookie_mark(key: &[u8]) -> String {
    let Ok(mut mac) = <Hmac<Sha1> as KeyInit>::new_from_slice(key) else {
        return String::from("|");
    };
    mac.update(TOKEN_COOKIE.as_bytes());
    mac.update(b"v2");
    let digest = mac.finalize().into_bytes();
    digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .chain([String::from("|")])
        .collect()
}
