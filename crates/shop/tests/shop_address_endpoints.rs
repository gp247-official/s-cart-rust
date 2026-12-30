//! Feature-Test: the storefront's read-only address endpoints — the fields of a country, the choices of one level
//! (only the wards of the chosen province), postcode results — answer JSON a browser may reuse privately; bad
//! parameters get `422`, a failing provider answers "fall back to typing", and a client asking too often gets `429`.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-data-endpoints
// @aidlc-story US-shop-address-dependent-select
// @aidlc-story US-shop-address-postcode-lookup
// @aidlc-story US-shop-address-free-text-fallback
// @aidlc-adr ADR-shop-address-provider-fault-isolation

mod support;

use std::sync::atomic::Ordering;

use gp247_core::testing::assert_test_database;
use laravel::testing::prelude::*;
use serde_json::json;
use support::address::{VN_OPTION_CALLS, countries, create, show_fields};

#[laravel::test(app = create)]
async fn the_schema_of_a_served_country_describes_dependent_selects(app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;

    app.get("/address/schema?country=vn")
        .await
        .assert_ok()
        .assert_header("cache-control", "private, max-age=300")
        .assert_json(json!({ "country": "VN", "provider": "FakeVN", "strict": true, "data_version": "test-1" }))
        .assert_json_fragment(json!({ "name": "ward", "input": "select", "component": "ward", "parent_field": "city" }))
        .assert_json_missing_path("store_id");
}

#[laravel::test(app = create)]
async fn a_country_without_provider_gets_a_free_text_schema(app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", false), ("country", true)]).await;

    app.get("/address/schema?country=US&context=address_book")
        .await
        .assert_ok()
        .assert_json(json!({ "country": "US", "provider": null }))
        .assert_json_fragment(json!({ "name": "city", "input": "text", "component": null }));
}

#[laravel::test(app = create)]
async fn choosing_a_province_lists_only_its_wards_and_the_list_is_reused(app: Application) {
    assert_test_database().await;
    countries().await;

    app.get("/address/options?country=VN&component=province")
        .await
        .assert_ok()
        .assert_header("cache-control", "private, max-age=3600")
        .assert_json_count_at("options", 2);
    app.get("/address/options?country=VN&component=ward&parent=01&lang=vi")
        .await
        .assert_ok()
        .assert_json(json!({ "fallback": false, "options": [{ "code": "00004" }, { "code": "00008" }] }))
        .assert_json_count_at("options", 2);
    let calls = VN_OPTION_CALLS.load(Ordering::SeqCst);
    app.get("/address/options?country=VN&component=ward&parent=01")
        .await
        .assert_ok();
    assert_eq!(VN_OPTION_CALLS.load(Ordering::SeqCst), calls, "served from the cache");
    app.get("/address/options?country=VN&component=ward&parent=00")
        .await
        .assert_ok()
        .assert_json_count_at("options", 0);
    app.get("/address/options?country=VN&component=ward&parent=00")
        .await
        .assert_ok();
    assert_eq!(
        VN_OPTION_CALLS.load(Ordering::SeqCst),
        calls + 2,
        "an empty list is not cached"
    );
}

#[laravel::test(app = create)]
async fn a_postcode_returns_the_address_it_belongs_to(app: Application) {
    assert_test_database().await;
    countries().await;

    app.get("/address/lookup?country=JP&postcode=100-0001")
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store")
        .assert_json(
            json!({ "fallback": false, "suggestions": [{ "components": { "prefecture": { "code": "13" } } }] }),
        );
    app.get("/address/lookup?country=JP&postcode=%E3%80%92%EF%BC%91%EF%BC%90%EF%BC%90%EF%BC%8D%EF%BC%90%EF%BC%90%EF%BC%90%EF%BC%91")
        .await
        .assert_ok();
}

#[laravel::test(app = create)]
async fn a_failing_provider_answers_fall_back_to_typing_and_nothing_is_reused(app: Application) {
    assert_test_database().await;
    countries().await;

    app.get("/address/options?country=KR&component=province")
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store")
        .assert_json(json!({ "fallback": true, "options": [] }));
    app.get("/address/lookup?country=SG&postcode=12345")
        .await
        .assert_ok()
        .assert_json(json!({ "fallback": true }));
}

#[laravel::test(app = create)]
async fn bad_parameters_are_refused_with_422(app: Application) {
    assert_test_database().await;
    countries().await;

    for url in [
        "/address/schema",
        "/address/schema?country=ZZ",
        "/address/schema?country=VN&context=nope",
        "/address/options?country=VN",
        "/address/options?country=VN&component=ward%3Bdrop",
        "/address/options?country=VN&component=street",
        "/address/options?country=VN&component=ward&parent=01%27--",
        "/address/lookup?country=JP",
        "/address/lookup?country=JP&postcode=%3Cb%3E1",
    ] {
        app.get(url).await.assert_status(422);
    }
}

#[laravel::test(app = create)]
async fn a_client_asking_for_postcodes_too_often_is_slowed_down(app: Application) {
    assert_test_database().await;
    countries().await;

    for _ in 0..20 {
        app.get("/address/lookup?country=JP&postcode=10000").await.assert_ok();
    }
    app.get("/address/lookup?country=JP&postcode=10000")
        .await
        .assert_status(429);
    app.get("/address/options?country=VN&component=province")
        .await
        .assert_ok();
}

#[laravel::test(app = create)]
async fn the_address_labels_are_seeded_once_and_refusals_speak_the_shoppers_language(app: Application) {
    use gp247_shop::shop_address::infrastructure::seed::seed_shop_address;

    assert_test_database().await;
    countries().await;
    let first = seed_shop_address().await.expect("seed");
    assert!(first >= 3, "the Unit's labels are added");
    assert_eq!(
        seed_shop_address().await.expect("seed again"),
        0,
        "only missing rows are added"
    );

    app.get("/address/schema?country=ZZ")
        .await
        .assert_status(422)
        .assert_json(json!({ "message": "This value is not valid." }));
}

#[laravel::test(app = create)]
async fn a_parent_sent_for_a_root_level_is_ignored_and_a_child_level_needs_its_parent(app: Application) {
    assert_test_database().await;
    countries().await;

    app.get("/address/options?country=VN&component=province")
        .await
        .assert_ok();
    let calls = VN_OPTION_CALLS.load(Ordering::SeqCst);
    for parent in ["a1", "b2", "c3"] {
        app.get(format!(
            "/address/options?country=VN&component=province&parent={parent}"
        ))
        .await
        .assert_ok()
        .assert_json_count_at("options", 2);
    }
    assert_eq!(
        VN_OPTION_CALLS.load(Ordering::SeqCst),
        calls,
        "made-up parents of a root level reuse the one cached list"
    );
    app.get("/address/options?country=VN&component=ward")
        .await
        .assert_ok()
        .assert_json(json!({ "options": [], "fallback": false }));
    assert_eq!(
        VN_OPTION_CALLS.load(Ordering::SeqCst),
        calls,
        "no call without a parent"
    );
}

#[laravel::test(app = create)]
async fn the_lang_parameter_picks_an_active_language_of_the_site(app: Application) {
    assert_test_database().await;
    countries().await;
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed languages");
    show_fields(&[("city", false), ("country", true)]).await;

    let label = |response: &laravel::testing::TestResponse| {
        let body: serde_json::Value = serde_json::from_str(&response.text()).expect("json");
        body["fields"]
            .as_array()
            .and_then(|f| f.iter().find(|f| f["name"] == "city"))
            .map(|f| f["label"].as_str().unwrap_or_default().to_string())
            .unwrap_or_default()
    };
    let english = label(app.get("/address/schema?country=US&lang=en").await.assert_ok());
    let vietnamese = label(app.get("/address/schema?country=US&lang=vi").await.assert_ok());
    let unknown = label(app.get("/address/schema?country=US&lang=zz").await.assert_ok());
    assert!(!english.is_empty() && english != vietnamese, "{english} / {vietnamese}");
    assert!(
        !unknown.is_empty(),
        "an unknown language falls back to the request's language"
    );
}
