//! Feature-Test: what a plugin may do to SEO — redirect an address of the platform a store came from to a content,
//! write redirects under its own registered source, and add fields to the organization's structured data without
//! replacing what the platform wrote.
// @aidlc-unit seo
// @aidlc-story US-SEO-legacy-path-redirect
// @aidlc-story US-SEO-plugin-redirect-source
// @aidlc-story US-SEO-jsonld-extenders
// @aidlc-adr ADR-seo-extension-registries
// @aidlc-adr ADR-seo-url-lifecycle-events

mod support;

use gp247_core::kernel::StoreId;
use gp247_front::seo::application::url_lifecycle::{
    check_content_redirect, check_legacy_path, redirect_legacy_path, redirect_to_content, remove_imported_redirect,
};
use gp247_front::seo::domain::legacy_path::Reason;
use laravel::testing::prelude::*;
use support::REDIRECT_SOURCE;
use support::admin::{ADMIN, owner};
use support::seo::{page, redirect, redirect_from, root_store, setting};

/// An importer redirects the old platform's address to the imported page — also while automatic redirects are
/// off — and visitors of the old address land on the page; writing twice changes nothing.
#[laravel::test(app = support::admin::create)]
async fn an_old_platform_address_is_redirected_to_the_imported_content(app: Application) {
    root_store().await;
    let store = StoreId::root();
    page("PAG-PLG-1", "about-imported-zz", "About", "", 1).await;
    setting("seo_redirect", "seo.auto_redirect_alias", "0").await;
    assert_eq!(
        check_legacy_path(&store, "/pages/about-us", "page", "about-imported-zz")
            .await
            .unwrap(),
        Reason::Ok
    );
    let id = redirect_legacy_path(&store, "/pages/about-us", "page", "about-imported-zz")
        .await
        .unwrap()
        .expect("redirect written");
    assert_eq!(
        redirect_from("/pages/about-us").await,
        Some(("/about-imported-zz.html".to_string(), 301, 1, "import".to_string()))
    );
    app.get("/pages/about-us")
        .await
        .assert_moved_permanently()
        .assert_redirect_to("/about-imported-zz.html");

    assert_eq!(
        check_legacy_path(&store, "/pages/about-us", "page", "about-imported-zz")
            .await
            .unwrap(),
        Reason::AlreadyRedirected
    );
    let again = redirect_legacy_path(&store, "/pages/about-us", "page", "about-imported-zz")
        .await
        .unwrap();
    assert_eq!(again, Some(id));

    // Undoing the import removes the redirect only while it is still the one the import wrote.
    assert!(
        !remove_imported_redirect(&store, id, "/somewhere-else", "2000-01-01 00:00:00")
            .await
            .unwrap()
    );
    assert!(
        remove_imported_redirect(&store, id, "/about-imported-zz.html", "2000-01-01 00:00:00")
            .await
            .unwrap()
    );
    assert_eq!(redirect_from("/pages/about-us").await, None);
}

/// An importer is told why an address cannot be redirected, and nothing is written: an address outside the site,
/// the content's own address, an address another content answers on, an address that already redirects elsewhere,
/// a content type nobody declared, and an address of the site itself (admin, API, sitemap, robots.txt, home).
#[laravel::test(app = support::admin::create)]
async fn addresses_that_cannot_be_redirected_are_refused_with_a_reason(_app: Application) {
    root_store().await;
    let store = StoreId::root();
    page("PAG-PLG-2", "target-zz", "Target", "", 1).await;
    page("PAG-PLG-3", "living-zz", "Living", "", 1).await;
    redirect("/kept-zz", "/chosen-by-the-owner-zz", 1, "manual").await;
    for (legacy, kind, expected) in [
        ("https://old-shop.example/a", "page", Reason::NotLocal),
        ("/target-zz.html", "page", Reason::SameAsTarget),
        ("/living-zz.html", "page", Reason::OwnedByContent),
        ("/kept-zz", "page", Reason::RedirectExists),
        ("/anything-zz", "no-such-type", Reason::UnsupportedType),
        ("/gp247_admin/page", "page", Reason::ReservedRoute),
        ("/api/orders", "page", Reason::ReservedRoute),
        ("/locale/vi", "page", Reason::ReservedRoute),
        ("/robots.txt", "page", Reason::ReservedRoute),
        ("/sitemap.xml", "page", Reason::ReservedRoute),
        ("/sitemap-pages-1.xml", "page", Reason::ReservedRoute),
        ("/0123456789abcdef0123456789abcdef.txt", "page", Reason::ReservedRoute),
        ("/", "page", Reason::ReservedRoute),
    ] {
        assert_eq!(
            check_legacy_path(&store, legacy, kind, "target-zz").await.unwrap(),
            expected,
            "{legacy}"
        );
        assert_eq!(
            redirect_legacy_path(&store, legacy, kind, "target-zz").await.unwrap(),
            None,
            "{legacy}"
        );
    }
    assert_eq!(
        redirect_from("/kept-zz").await.map(|row| row.0),
        Some("/chosen-by-the-owner-zz".to_string())
    );
}

/// A plugin writes redirects under the source it registered, shown with the plugin's label on the redirect
/// screen; a source nobody registered writes nothing.
#[laravel::test(app = support::admin::create)]
async fn a_plugin_writes_redirects_under_its_registered_source(app: Application) {
    root_store().await;
    let store = StoreId::root();
    let owner = owner().await;
    page("PAG-PLG-4", "landing-zz", "Landing", "", 1).await;
    assert_eq!(
        check_content_redirect(&store, "/campaign-zz", "page", "landing-zz", REDIRECT_SOURCE)
            .await
            .unwrap(),
        Reason::Ok
    );
    let id = redirect_to_content(&store, "/campaign-zz", "page", "landing-zz", REDIRECT_SOURCE)
        .await
        .unwrap()
        .expect("redirect written");
    assert_eq!(
        redirect_from("/campaign-zz").await,
        Some(("/landing-zz.html".to_string(), 301, 1, REDIRECT_SOURCE.to_string()))
    );
    let again = redirect_to_content(&store, "/campaign-zz", "page", "landing-zz", REDIRECT_SOURCE)
        .await
        .unwrap();
    assert_eq!(again, Some(id));
    app.get(format!("{ADMIN}/seo_redirect"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("rows.0.source", REDIRECT_SOURCE)
        .equals("rows.0.source_label", "Test importer");

    assert_eq!(
        check_content_redirect(&store, "/other-zz", "page", "landing-zz", "nobody")
            .await
            .unwrap(),
        Reason::UnknownSource
    );
    assert_eq!(
        redirect_to_content(&store, "/other-zz", "page", "landing-zz", "nobody")
            .await
            .unwrap(),
        None
    );
    assert_eq!(redirect_from("/other-zz").await, None);
}

/// A plugin's fields join the organization's structured data; a field the platform already wrote keeps the
/// platform's value.
#[laravel::test(app = support::admin::create)]
async fn a_plugin_adds_fields_to_the_structured_data_without_replacing_any(app: Application) {
    root_store().await;
    page("PAG-PLG-5", "ld-plugin-zz", "Structured", "", 1).await;
    app.get("/ld-plugin-zz.html")
        .await
        .assert_ok()
        .assert_see(r#""slogan":"Plugin slogan""#)
        .assert_dont_see("Hijacked");
}
