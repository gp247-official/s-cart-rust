//! Feature-Test: strangers cannot make the server store large files — a form with a file is refused from its size where no
//! file belongs, and before it is read where only administrators may upload.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-form-size-limit

use gp247_core::testing::assert_test_database;
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;

const MB: usize = 1024 * 1024;

/// A form of the storefront takes no file, so one of a few megabytes is too large.
#[laravel::test]
async fn a_form_without_uploads_refuses_a_large_file(app: Application) {
    assert_test_database().await;
    for path in ["/customer/login", "/gp247_admin/auth/login"] {
        app.post(path)
            .attach("file", Attachment::from_data(vec![0u8; 3 * MB], "a.png"))
            .await
            .assert_status(413);
    }
}

/// A visitor who does not come from a page of the site is refused before the file is read: a file over the limit would
/// otherwise be answered with "too large".
#[laravel::test]
async fn an_upload_from_elsewhere_is_refused_unread(app: Application) {
    assert_test_database().await;
    let other = laravel::crypt::encrypt_string("0123456789012345678901234567890123456789|a-session").expect("sealed");
    for path in ["/gp247_admin/uploads/file", "/gp247_admin/extension/upload"] {
        // The last three claim a token: a made-up one, an empty one, and another cookie of the site in its place.
        for (site, name, value) in [
            ("cross-site", "x-other", "1"),
            ("none", "x-other", "1"),
            ("none", "x-xsrf-token", "made-up"),
            ("none", "x-csrf-token", ""),
            ("none", "x-xsrf-token", other.as_str()),
        ] {
            app.post(path)
                .header("sec-fetch-site", site)
                .header(name, value)
                .attach("file", Attachment::from_data(vec![0u8; 30 * MB], "a.png"))
                .await
                .assert_forbidden();
        }
    }
}

/// The page of an administrator whose browser does not tell the origin (a site without HTTPS) sends the token cookie back in
/// a header: that upload goes on to the sign-in.
#[laravel::test]
async fn an_upload_with_the_token_of_the_site_goes_on(app: Application) {
    assert_test_database().await;
    let page = app.get("/gp247_admin/auth/login").await;
    let sealed = page
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|cookie| cookie.to_str().ok()?.strip_prefix("XSRF-TOKEN="))
        .map(|cookie| {
            cookie
                .split(';')
                .next()
                .unwrap_or_default()
                .replace("%3D", "=")
                .replace("%2B", "+")
                .replace("%2F", "/")
        })
        .next()
        .expect("the token cookie");
    app.post("/gp247_admin/uploads/file")
        .header("sec-fetch-site", "none")
        .header("x-xsrf-token", sealed)
        .with_cookies_from(&page)
        .attach("file", Attachment::from_data(vec![0u8; 1000], "a.png"))
        .await
        .assert_redirect_contains("login");
}
