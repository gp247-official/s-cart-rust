//! Feature-Test: installing an extension from the marketplace. The site looks the item up, downloads it from the
//! marketplace host only, and puts it through the same checks as an upload; whatever is wrong with the answer or
//! the package, nothing is installed.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

mod support;

use std::fs;

use gp247_core::plugin_manager::application::lifecycle::StagedStatus;
use gp247_core::plugin_manager::application::marketplace::client::{MarketplaceClient, MarketplaceError};
use gp247_core::plugin_manager::application::marketplace::config::MarketplaceConfig;
use gp247_core::plugin_manager::application::marketplace::download::{Download, DownloadError};
use gp247_core::plugin_manager::application::online_install::{OnlineIntent, OnlineOutcome, install_online};
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;
use support::extension_packages::{Package, log_of, raw_zip, refusal_codes, service, zip_dir};
use support::external_services::{assert_offers_only_http_1, tls_greeting};
use support::online_market::{
    Offer, connected, install, install_and_approve, main_key, market, query, running, stranger_key, zip_response,
};

/// The command line runs on the main thread, whose stack holds 1 MB on Windows: the futures of an install must stay
/// small there, or the process dies in the middle of it.
#[laravel::test(app = connected)]
async fn an_install_fits_the_stack_of_the_command_line(_app: Application) {
    assert_test_database().await;
    let service = service().await;
    let actor = Actor::cli();
    let target = (ExtensionGroup::Plugins, "Banner");
    let size = std::mem::size_of_val(&install_online(&service, target, None, OnlineIntent::Install, &actor));
    assert!(size < 8 * 1024, "{size} bytes");
}

/// Files left in the staging directory of the test application.
async fn staged_leftovers() -> usize {
    let root = service().await.config().staging_dir();
    fs::read_dir(root).map_or(0, |entries| entries.count())
}

/// A free plugin is downloaded, waits for its permissions to be approved, then runs; its public address gets no
/// license, and nothing downloaded is left behind.
#[laravel::test(app = connected)]
async fn a_free_plugin_is_installed_after_its_permissions_are_approved(_app: Application) {
    assert_test_database().await;
    let http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    let outcome = install("Banner").await.expect("install");
    let OnlineOutcome::Staged(staged) = outcome else {
        panic!("not staged: {outcome:?}");
    };
    assert_eq!(staged.status, StagedStatus::PendingApproval);
    assert_eq!(running("Banner").await, None, "nothing runs before the approval");
    http.assert_sent(|r| {
        r.url().contains("/process/filev3")
            && query(r, "key").as_deref() == Some("sku-Banner")
            && query(r, "platform").as_deref() == Some("rust")
            && r.header("gp247-api-license").is_none()
    });
    http.assert_sent(|r| {
        r.url().contains("/plugins")
            && query(r, "compat").as_deref() == Some("all")
            && r.has_header("gp247-api-license", "site-connection-license")
            && r.has_header("gp247-api-domain", "https://shop.example.com")
    });
    service()
        .await
        .approve(
            ExtensionGroup::Plugins,
            "Banner",
            &staged.permissions_hash,
            &Actor::cli(),
        )
        .await
        .expect("approve");
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
    assert_eq!(staged_leftovers().await, 0);
}

/// A package changed by one byte after it was signed is refused, whether or not the marketplace announces the
/// checksum of the changed file.
#[laravel::test(app = connected)]
async fn a_package_changed_by_one_byte_is_refused(_app: Application) {
    assert_test_database().await;
    let changed = || {
        let dir = Package::plugin("Banner", "1.0").build();
        let offer = Offer::of_directory(&dir, main_key());
        let partial = dir.join("views/blocks/banner_banner.html");
        let mut content = fs::read(&partial).expect("read partial");
        content[1] ^= 1;
        fs::write(&partial, content).expect("change one byte");
        (offer, fs::read(zip_dir(&dir)).expect("read zip"))
    };
    let (offer, bytes) = changed();
    let http = market(vec![offer.clone().serving(bytes.clone(), false)]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::ChecksumMismatch]);
    drop(http);
    let _http = market(vec![offer.serving(bytes, true)]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::ChecksumMismatch]);
    assert_eq!(running("Banner").await, None);
    assert_eq!(staged_leftovers().await, 0);
}

/// A package signed with a key the marketplace does not own is refused — before the download when the listing
/// names that key, after it when the listing lies.
#[laravel::test(app = connected)]
async fn a_package_signed_with_an_unknown_key_is_refused(_app: Application) {
    assert_test_database().await;
    let offer = Offer::of(Package::plugin("Banner", "1.0"), stranger_key());
    let http = market(vec![offer.clone()]);
    assert_eq!(
        refusal_codes(&install("Banner").await),
        [ProblemCode::SignatureUntrusted]
    );
    http.assert_not_sent(|r| r.url().contains("/process/filev3"));
    drop(http);
    let lying = offer.with(|item| item["signer_key_id"] = json!(main_key().key_id));
    let _http = market(vec![lying]);
    assert_eq!(
        refusal_codes(&install("Banner").await),
        [ProblemCode::SignatureUntrusted]
    );
}

/// A key an administrator trusts for uploads does not sign what comes from the marketplace.
#[laravel::test(app = connected)]
async fn a_key_an_administrator_added_does_not_vouch_for_the_marketplace(_app: Application) {
    assert_test_database().await;
    service()
        .await
        .add_key(&stranger_key().public_key, "a developer", &Actor::cli())
        .await
        .expect("trust the developer");
    let offer = Offer::of(Package::plugin("Banner", "1.0"), stranger_key())
        .with(|item| item["signer_key_id"] = json!(main_key().key_id));
    let _http = market(vec![offer]);
    assert_eq!(
        refusal_codes(&install("Banner").await),
        [ProblemCode::SignatureUntrusted]
    );
}

/// A package for another platform is refused, by the listing and by its own manifest.
#[laravel::test(app = connected)]
async fn a_package_for_another_platform_is_refused(_app: Application) {
    assert_test_database().await;
    let php = Package::plugin("Banner", "1.0").manifest(|m| m["platforms"] = json!(["php"]));
    let offer = Offer::of(php, main_key());
    let http = market(vec![offer.clone()]);
    assert_eq!(
        refusal_codes(&install("Banner").await),
        [ProblemCode::PlatformUnsupported]
    );
    drop(http);
    let _http = market(vec![offer.with(|item| item["platforms"] = json!(["rust"]))]);
    assert_eq!(
        refusal_codes(&install("Banner").await),
        [ProblemCode::PlatformUnsupported]
    );
}

/// The package must be the extension asked for, not another one the marketplace signed.
#[laravel::test(app = connected)]
async fn another_extension_in_the_package_is_refused(_app: Application) {
    assert_test_database().await;
    let other = Offer::of(Package::plugin("Other", "1.0"), main_key());
    let _http = market(vec![other.with(|item| item["key"] = json!("Banner"))]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::KeyMismatch]);
    assert_eq!(staged_leftovers().await, 0);
}

/// An item this core cannot run is refused even when the request is sent by hand, naming the core it needs.
#[laravel::test(app = connected)]
async fn an_item_for_a_newer_core_is_refused(_app: Application) {
    assert_test_database().await;
    let offer = Offer::of(Package::plugin("Banner", "1.0"), main_key()).with(|item| {
        item["compatible"] = json!(false);
        item["gp247_version"] = json!("9.1,9.2");
    });
    let http = market(vec![offer]);
    let result = install("Banner").await;
    assert_eq!(refusal_codes(&result), [ProblemCode::NotCompatible]);
    assert!(result.unwrap_err().to_string().contains("9.1+"));
    http.assert_not_sent(|r| r.url().contains("/process/filev3"));
}

/// Nothing but a zip from the marketplace itself is taken: a redirect is not followed, a page or an error is not
/// saved, a file larger than any package is not read.
#[laravel::test(app = connected)]
async fn only_a_zip_from_the_marketplace_itself_is_taken(_app: Application) {
    assert_test_database().await;
    let cases = [
        (
            client::response()
                .status(302)
                .header("location", "https://evil.example/x.zip"),
            ProblemCode::MarketplaceBadResponse,
        ),
        (
            client::response()
                .header("content-type", "text/html")
                .body("<html>login</html>"),
            ProblemCode::MarketplaceBadResponse,
        ),
        (
            client::response().json(json!({ "error": 1, "msg": "Data not found", "detail": "Package file missing" })),
            ProblemCode::MarketplaceBadResponse,
        ),
        (
            zip_response(vec![0u8; 25 * 1024 * 1024 + 1]),
            ProblemCode::PackageTooLarge,
        ),
        (client::response().status(503), ProblemCode::MarketplaceUnreachable),
        (client::response().status(429), ProblemCode::MarketplaceUnreachable),
    ];
    let listing = Offer::of(Package::plugin("Banner", "1.0"), main_key()).item;
    for (answer, expected) in cases {
        let _http = client::fake()
            .with(
                "market.example/api/v2/plugins*",
                json!({ "current_page": 1, "last_page": 1, "total": 1, "data": [listing.clone()] }),
            )
            .with("market.example/process/filev3*", answer)
            .prevent_stray_requests();
        assert_eq!(refusal_codes(&install("Banner").await), [expected]);
    }
    assert_eq!(staged_leftovers().await, 0);
    let not_a_zip = Offer::of(Package::plugin("Banner", "1.0"), main_key()).serving(b"PK no".to_vec(), true);
    let _http = market(vec![not_a_zip]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::InvalidLayout]);
}

/// A zip written by a hostile hand meets the same intake rules as an upload.
#[laravel::test(app = connected)]
async fn a_hostile_zip_meets_the_rules_of_an_upload(_app: Application) {
    assert_test_database().await;
    let zip = fs::read(raw_zip(&[("../../evil.html", b"x"), ("gp247.json", b"{}")])).expect("read zip");
    let _http = market(vec![
        Offer::of(Package::plugin("Banner", "1.0"), main_key()).serving(zip, true),
    ]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::UnsafeEntry]);
}

/// An extension registered here whose files are gone is refused before anything is asked of the marketplace.
#[laravel::test(app = connected)]
async fn an_orphan_is_refused_before_any_request(_app: Application) {
    assert_test_database().await;
    let http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    install_and_approve("Banner").await;
    let folder = service().await.active().kinds().all()[0].storage().join("Banner");
    fs::remove_dir_all(folder).expect("lose the files");
    drop(http);
    let http = market(Vec::new());
    let result = install("Banner").await;
    assert_eq!(refusal_codes(&result), [ProblemCode::OrphanSourceMissing]);
    assert!(result.unwrap_err().to_string().contains("ext-forget"));
    http.assert_nothing_sent();
}

/// Asking twice for a version that already waits for approval does not download it twice.
#[laravel::test(app = connected)]
async fn a_version_waiting_for_approval_is_not_downloaded_again(_app: Application) {
    assert_test_database().await;
    let http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    install("Banner").await.expect("first install");
    let sent = http.recorded().len();
    let again = install("Banner").await.expect("second install");
    assert_eq!(again, OnlineOutcome::AlreadyPending { version: "1.0".into() });
    assert_eq!(http.recorded().len(), sent + 1, "only the listing was read again");
}

/// Two clicks at once download once: the second is told the first is still at work.
#[laravel::test(app = connected)]
async fn a_second_click_does_not_start_a_second_install(_app: Application) {
    assert_test_database().await;
    let _http = market(vec![Offer::of(Package::plugin("Banner", "1.0"), main_key())]);
    let held = laravel::cache::lock("gp247:extension-online:Plugins:Banner", 60.seconds()).expect("lock");
    let result = held
        .get(async || Ok(install("Banner").await))
        .await
        .expect("cache")
        .expect("the lock was free");
    assert_eq!(refusal_codes(&result), [ProblemCode::Busy]);
}

/// Items the marketplace does not have, and keys that are not keys, are not found.
#[laravel::test(app = connected)]
async fn an_unknown_extension_is_not_found_and_the_refusal_is_logged(_app: Application) {
    assert_test_database().await;
    let http = market(vec![Offer::of(Package::plugin("BannerPro", "1.0"), main_key())]);
    assert_eq!(refusal_codes(&install("Banner").await), [ProblemCode::NotFound]);
    let log = log_of("Banner").await;
    assert_eq!(log, [("rejected".into(), "rejected".into(), Some("not_found".into()))]);
    let sent = http.recorded().len();
    assert_eq!(refusal_codes(&install("../Banner").await), [ProblemCode::NotFound]);
    assert_eq!(http.recorded().len(), sent, "a key that is not one is never sent");
}

/// The item asked for is found by its exact key even behind a page of others whose names match.
#[laravel::test(app = connected)]
async fn an_item_is_found_behind_others_that_match_its_name(_app: Application) {
    assert_test_database().await;
    let banner = Offer::of(Package::plugin("Banner", "1.0"), main_key());
    let mut offers: Vec<Offer> = (0..35)
        .map(|n| banner.clone().with(|item| item["key"] = json!(format!("Banner{n}"))))
        .collect();
    offers.push(banner);
    let http = market(offers);
    install("Banner").await.expect("found on the second page");
    http.assert_sent(|r| query(r, "page[number]").as_deref() == Some("2"));
}

/// A marketplace that sends a byte now and then does not hold the site: a call and a download end at their limit.
#[laravel::test(app = connected)]
async fn a_trickling_marketplace_is_given_up_on(_app: Application) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("listen");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let head = "HTTP/1.1 200 OK\r\ncontent-type: application/zip\r\ncontent-length: 100000\r\n\r\n";
                let mut next = head.as_bytes();
                while socket.writable().await.is_ok() && socket.try_write(next).is_ok() {
                    next = b" ";
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            });
        }
    });
    let config = MarketplaceConfig {
        library_api: format!("http://{address}/api/v2"),
        api_license: None,
        update_check_ttl_hours: 6,
    };
    let client = MarketplaceClient::with_limits(400, 400);
    let started = std::time::Instant::now();
    let download = client.download(&config, &Download::Free { sku: "x" }, "0.1.0").await;
    assert_eq!(download, Err(DownloadError::Market(MarketplaceError::Unreachable)));
    assert_eq!(client.register(&config).await, Err(MarketplaceError::Unreachable));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

/// The marketplace is asked over HTTP/1.1, the protocol its limits are checked on.
#[laravel::test(app = connected)]
async fn the_marketplace_is_asked_over_http_1(_app: Application) {
    let (base, greeting) = tls_greeting().await;
    let config = MarketplaceConfig {
        library_api: format!("{base}/api/v2"),
        api_license: None,
        update_check_ttl_hours: 6,
    };
    let answer = MarketplaceClient::with_limits(5_000, 5_000).register(&config).await;
    assert_eq!(answer, Err(MarketplaceError::Unreachable));
    assert_offers_only_http_1(&greeting.await.expect("a greeting"));
}
