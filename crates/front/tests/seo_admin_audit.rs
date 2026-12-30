//! Feature-Test: the "SEO check" screen and the health check built on it — a run lists what to fix and what to
//! review with examples leading to the edit screen, SEO rows of deleted content are cleaned on request, and the
//! doctor warns only when something must be fixed.
// @aidlc-unit seo
// @aidlc-story US-SEO-audit
// @aidlc-story US-SEO-health-alert
// @aidlc-adr ADR-seo-audit-and-health

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::system_cli::application::health_checks::HealthCheck;
use gp247_core::system_cli::domain::health::HealthLevel;
use gp247_front::seo::application::audit;
use gp247_front::seo::domain::audit::{Code, Finding, Level};
use gp247_front::seo::infrastructure::checks::SeoAuditCheck;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, assert_front_page, create, owner};
use support::seo::{not_found, page, redirect, root_store, seo_meta, seo_rows, setting};

/// The finding of `code` in the last run of the root store.
async fn finding(code: Code) -> Option<Finding> {
    audit::latest(&StoreId::root())
        .await
        .expect("a run is kept")
        .findings
        .into_iter()
        .find(|finding| finding.code == code)
}

/// A store with one problem of each kind the content and redirect checks look for.
async fn troubled_store() {
    root_store().await;
    page("PAG-AUD-1", "hidden-zz", "Hidden page", "Described", 1).await;
    seo_meta("page", "PAG-AUD-1", 1, "", "").await;
    page("PAG-AUD-2", "bare-zz", "Twin title", "", 1).await;
    page("PAG-AUD-3", "twin-zz", "Twin title", "Described", 1).await;
    page("PAG-AUD-4", "away-zz", "Away page", "Described", 1).await;
    seo_meta("page", "PAG-AUD-4", 0, "", "https://another-shop.example/away").await;
    page("PAG-AUD-5", "draft-zz", "Twin title", "", 0).await;
    seo_meta("page", "PAG-GONE", 0, "Left behind", "").await;
    redirect("/loop-a-zz", "/loop-b-zz", 1, "manual").await;
    redirect("/loop-b-zz", "/loop-a-zz", 1, "manual").await;
    redirect("/hop-zz", "/hop-2-zz", 1, "manual").await;
    redirect("/hop-2-zz", "/end-zz", 1, "manual").await;
    redirect("/dead-zz", "/gone-zz", 1, "manual").await;
    not_found("/gone-zz", 3).await;
    setting("seo_not_found", "seo.log_404", "1").await;
}

/// A run finds each problem once, counts it, and puts it in the right group with examples; switched-off contents
/// are not looked at, nor a plugin's content type whose table does not exist.
#[laravel::test(app = create)]
async fn a_check_lists_what_to_fix_and_what_to_review(app: Application) {
    troubled_store().await;
    let owner = owner().await;
    app.post(format!("{ADMIN}/seo_audit/run"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();

    let noindex = finding(Code::ContentNoindex).await.expect("noindex content found");
    assert_eq!((noindex.level, noindex.count), (Level::Fix, 1));
    assert_eq!(noindex.examples[0].label, "Hidden page");
    assert_eq!(noindex.examples[0].url, "page?edit=PAG-AUD-1");
    assert_eq!(finding(Code::CanonicalOffsite).await.map(|found| found.count), Some(1));
    assert_eq!(finding(Code::RedirectLoop).await.map(|found| found.count), Some(1));
    let dead = finding(Code::RedirectToMissing)
        .await
        .expect("redirect to a missing page found");
    assert_eq!(dead.count, 1);
    assert_eq!(dead.examples[0].label, "/dead-zz → /gone-zz");

    let missing = finding(Code::MissingDescription)
        .await
        .expect("missing description found");
    assert_eq!((missing.level, missing.count), (Level::Review, 1));
    assert_eq!(missing.examples[0].id, "PAG-AUD-2");
    assert_eq!(finding(Code::DuplicateTitle).await.map(|found| found.count), Some(2));
    assert!(finding(Code::RedirectChain).await.is_some_and(|found| found.count >= 1));
    assert_eq!(finding(Code::OrphanSeoRows).await.map(|found| found.count), Some(1));
    assert_eq!(
        finding(Code::NoSearchVerification).await.map(|found| found.count),
        Some(1)
    );
    assert!(finding(Code::RobotsBlocksSite).await.is_none());

    let screen = app
        .get(format!("{ADMIN}/seo_audit"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&screen, "front::seo/Audit");
    screen
        .equals("complete", true)
        .equals("running", false)
        .has_count("toFix", 4)
        .equals("toFix.0.code", "content_noindex")
        .equals("toFix.0.label", "admin.seo_audit.code_content_noindex");
}

/// A robots.txt closing the whole site and a sitemap with every catalog source off are reported; fixing the
/// settings and checking again clears them.
#[laravel::test(app = create)]
async fn store_settings_that_hide_the_site_are_reported_until_fixed(app: Application) {
    root_store().await;
    let owner = owner().await;
    setting("seo_meta", "seo.robots_txt", "User-agent: *\nDisallow: /").await;
    setting("seo_meta", "seo.verify_google", "g00gle-Code_1").await;
    audit::run(&StoreId::root()).await.expect("check runs");
    assert_eq!(
        finding(Code::RobotsBlocksSite).await.map(|found| found.level),
        Some(Level::Fix)
    );
    assert!(finding(Code::NoSearchVerification).await.is_none());
    assert!(finding(Code::StoreMissingOgImage).await.is_some());

    setting("seo_meta", "seo.robots_txt", "").await;
    app.post(format!("{ADMIN}/seo_audit/run"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    assert!(finding(Code::RobotsBlocksSite).await.is_none());
}

/// "Clean up" removes the SEO rows whose content no longer exists and keeps those of living content.
#[laravel::test(app = create)]
async fn cleaning_removes_only_the_seo_rows_of_deleted_content(app: Application) {
    root_store().await;
    let owner = owner().await;
    page("PAG-AUD-6", "alive-zz", "Alive", "Described", 1).await;
    seo_meta("page", "PAG-AUD-6", 0, "Kept title", "").await;
    seo_meta("page", "PAG-GONE-2", 0, "Left behind", "").await;
    seo_meta("no-such-type", "X-1", 0, "Of a plugin that is off", "").await;
    app.post(format!("{ADMIN}/seo_audit/clean"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    assert_eq!(seo_rows("page", "PAG-AUD-6").await, 1);
    assert_eq!(seo_rows("page", "PAG-GONE-2").await, 0);
    // WHY: rows of a type nobody declares now may belong to a plugin switched off for a while; they are kept.
    assert_eq!(seo_rows("no-such-type", "X-1").await, 1);
    assert!(finding(Code::OrphanSeoRows).await.is_none());
}

/// The health check never runs the check itself: it says "not checked" before any run, warns when the last run
/// found something to fix, and is fine when only things to review are left.
#[laravel::test(app = create)]
async fn the_health_check_reads_the_last_run(_app: Application) {
    root_store().await;
    let before = SeoAuditCheck.run().await.expect("health check");
    assert_eq!(before.level, HealthLevel::Info);
    assert!(audit::latest(&StoreId::root()).await.is_none());

    page("PAG-AUD-7", "quiet-zz", "Quiet", "", 1).await;
    audit::run(&StoreId::root()).await.expect("check runs");
    assert_eq!(SeoAuditCheck.run().await.expect("health check").level, HealthLevel::Ok);

    seo_meta("page", "PAG-AUD-7", 1, "", "").await;
    audit::run(&StoreId::root()).await.expect("check runs");
    let after = SeoAuditCheck.run().await.expect("health check");
    assert_eq!(after.level, HealthLevel::Warning);
    assert_eq!(after.items, ["content_noindex: 1"]);
    assert_eq!(SeoAuditCheck.name(), "seo_audit");
}
