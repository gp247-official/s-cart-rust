//! A second barrier in front of the media tree: whatever file ends up there, a browser that opens it directly runs
//! nothing in it (ADR-admin-shell-media-manager).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

use laravel::http::{HeaderValue, Next, header, middleware};
use laravel::prelude::*;

use crate::admin_shell::domain::media_path::MEDIA_ROOT;

/// Policy of a file of the media tree: no script, no form, no request of its own, and not the site's origin.
const MEDIA_POLICY: &str = "sandbox; default-src 'none'";

/// Adds [`MEDIA_POLICY`] to every answer below the media root.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[middleware]
pub async fn media_headers(request: Request, next: Next) -> laravel::Result<Response> {
    let media = is_media_path(request.path());
    let mut response = next.run(request).await;
    if media {
        response
            .headers_mut()
            .insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(MEDIA_POLICY));
    }
    Ok(response)
}

/// Whether the web server would look for `path` inside the media tree. It decodes `%64ata` and skips empty and `.`
/// segments before it looks, and some disks ignore case, so the same is done here.
fn is_media_path(path: &str) -> bool {
    let decoded = decode(path);
    let mut segments = decoded
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty() && *segment != ".");
    let first = segments.next().unwrap_or_default();
    first.eq_ignore_ascii_case(MEDIA_ROOT.trim_start_matches('/')) && segments.next().is_some()
}

/// `path` with its `%XX` escapes decoded; a broken escape stays as it is.
fn decode(path: &str) -> String {
    let mut out = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, tail @ ..] = rest {
        let escaped = (*first == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        out.push(escaped.unwrap_or(*first));
        rest = if escaped.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_media_tree_is_covered() {
        for path in [
            "/data/banner/a.png",
            "//data/a.png",
            "/%64ata/a.png",
            "/%2e/data/a.png",
            "/data%2fa.png",
            "/DATA/a.png",
        ] {
            assert!(is_media_path(path), "{path}");
        }
        assert!(!is_media_path("/data"));
        assert!(!is_media_path("/database/x") && !is_media_path("/%zzdata/%4"));
        assert!(!is_media_path("/build/data/x.js"));
    }
}
