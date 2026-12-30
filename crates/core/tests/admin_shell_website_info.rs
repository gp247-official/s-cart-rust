//! Feature-Test: the site owner edits the store's own information on the "Website information" screen — images,
//! contact details, language, domain and the texts of every language — and closes the store for maintenance, without
//! touching another store or saving half of a refused form.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-009
// @aidlc-story US-DEP-005
// @aidlc-story US-UI-004
// @aidlc-adr ADR-admin-shell-website-info-screen

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use gp247_core::CoreServiceProvider;
use gp247_core::admin_shell::application::store_info::{self, StoreInfoChanged, StoreInfoInput};
use gp247_core::admin_shell::application::store_info_fields::{
    StoreChoice, StoreField, StoreFieldFuture, StoreInfoField, StoreInfoFields, register_store_info_field,
};
use gp247_core::admin_shell::domain::store_info::StoreRule;
use gp247_core::admin_shell::{AdminStore, AdminUser};
use gp247_core::compat_foundation::application::store_state::StoreStates;
use gp247_core::kernel::StoreId;
use gp247_core::testing::{
    ConcurrentDatabase, assert_crate_page, assert_test_database, guarded_concurrent_application,
};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::event;
use laravel::foundation::ServiceProvider;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const SCREEN: &str = "/gp247_admin/store_info";
const SWITCH: &str = "/gp247_admin/store_info/active";
const OTHER: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// A currency field as the shop registers one: `USD` and `VND` may be chosen.
struct TwoCurrencies;

impl StoreInfoField for TwoCurrencies {
    fn field(&self) -> StoreField {
        StoreField::Currency
    }

    fn choices<'a>(&'a self, _store: &'a StoreId) -> StoreFieldFuture<'a, Vec<StoreChoice>> {
        Box::pin(async {
            Ok(["USD", "VND"]
                .map(|code| StoreChoice {
                    value: code.into(),
                    label: format!("{code} name"),
                })
                .to_vec())
        })
    }

    fn accepts<'a>(&'a self, _store: &'a StoreId, value: &'a str) -> StoreFieldFuture<'a, bool> {
        Box::pin(async move { Ok(["USD", "VND"].contains(&value)) })
    }
}

/// Registers [`TwoCurrencies`] twice: the second one must be ignored.
struct CurrencyProvider;

impl ServiceProvider for CurrencyProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        register_store_info_field(config, Arc::new(TwoCurrencies));
        register_store_info_field(config, Arc::new(TwoCurrencies));
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The core with a crate that registers a currency field.
fn with_currencies() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(CurrencyProvider);
        })
        .create()
}

/// The root store as an installed site has it, with English and Vietnamese active and French switched off.
async fn site() -> AdminUser {
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, logo, icon, language, currency, status, active)
         VALUES ('1', 's-cart', 'main.test', '/s-cart/logo.png', '/s-cart/favicon.png', 'en', 'USD', 1, 1)
         ON CONFLICT (id) DO UPDATE SET domain = 'main.test', logo = '/s-cart/logo.png', icon = '/s-cart/favicon.png',
             language = 'en', currency = 'USD', status = 1, active = 1"
    )
    .insert()
    .await
    .expect("root store");
    db::query!("DELETE FROM gp247_admin_language")
        .delete()
        .await
        .expect("languages");
    db::query!(
        "INSERT INTO gp247_admin_language (name, code, icon, status, rtl, sort)
         VALUES ('English', 'en', '', 1, 0, 1), ('Tiếng Việt', 'vi', '', 1, 0, 2), ('Français', 'fr', '', 0, 0, 3)"
    )
    .insert()
    .await
    .expect("languages");
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;
    admin
}

/// The form as the screen posts it for the store of [`site`].
fn form() -> Value {
    json!({
        "logo": "/s-cart/logo.png", "icon": "/s-cart/favicon.png", "og_image": "",
        "phone": "", "long_phone": "", "email": "", "time_active": "", "address": "", "office": "", "warehouse": "",
        "domain": "main.test", "language": "en", "currency": "USD",
        "descriptions": {"en": {"name": "Shop"}, "vi": {"name": "Cửa hàng"}},
    })
}

/// [`form`] with some fields replaced.
fn form_with(changes: Value) -> Value {
    let mut form = form();
    for (key, value) in changes.as_object().expect("object") {
        form[key] = value.clone();
    }
    form
}

/// Column `column` of store `id`, as text.
async fn column(id: &str, column: &'static str) -> String {
    db::table("gp247_admin_store")
        .filter(db::col("id").eq(id))
        .pluck::<Option<String>>(column)
        .await
        .expect("column")
        .into_iter()
        .flatten()
        .next()
        .unwrap_or_default()
}

/// Number column `column` of store `id`.
async fn number(id: &str, column: &'static str) -> i32 {
    db::table("gp247_admin_store")
        .filter(db::col("id").eq(id))
        .pluck::<i32>(column)
        .await
        .expect("column")[0]
}

/// Name and maintenance note of store `id` in `lang`.
async fn texts(id: &str, lang: &str) -> Option<(String, String)> {
    db::query!(
        "SELECT COALESCE(name, ''), COALESCE(maintain_note, '') FROM gp247_admin_store_description
         WHERE store_id = {id} AND lang = {lang}"
    )
    .select_one_as::<(String, String)>()
    .await
    .expect("texts")
}

#[laravel::test(app = with_currencies)]
async fn the_owner_sees_and_saves_the_information_of_the_website(app: Application) {
    assert_test_database().await;
    let admin = site().await;

    let page = app.get(SCREEN).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::store/WebsiteInfo", env!("CARGO_MANIFEST_DIR"));
    page.equals("info.logo", "/s-cart/logo.png")
        .equals("info.domain", "main.test")
        .equals("info.active", true)
        .equals("info.descriptions.vi.name", "")
        .equals(
            "languages",
            json!([{"code": "en", "name": "English"}, {"code": "vi", "name": "Tiếng Việt"}]),
        )
        .equals("currencies.1", json!({"value": "VND", "label": "VND name"}))
        .equals("templates", Value::Null)
        .equals("canEditDomain", true)
        .equals("imageFolder", "/data/logo")
        .equals("limits.phone", 20);

    let events = event::fake();
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(form_with(json!({
            "logo": "/data/logo/new.png", "phone": " 1900 <1234> ", "email": "shop@example.test",
            "address": "12 Lê Lợi & Co", "time_active": "8:00\n17:00", "language": "vi", "currency": "VND",
            "descriptions": {
                "en": {"name": "Shop \"A\" & <b>B</b>", "maintain_note": "Back at 5"},
                "vi": {"name": "Cửa hàng", "maintain_content": "<p>Đóng cửa</p>"},
                "fr": {"name": "Boutique"},
            },
        })))
        .await
        .assert_redirect();
    assert_eq!(column("1", "logo").await, "/data/logo/new.png");
    assert_eq!(column("1", "icon").await, "/s-cart/favicon.png");
    assert_eq!(column("1", "phone").await, "1900 <1234>");
    assert_eq!(column("1", "address").await, "12 Lê Lợi & Co");
    assert_eq!(column("1", "time_active").await, "8:00\n17:00");
    assert_eq!(column("1", "language").await, "vi");
    assert_eq!(column("1", "currency").await, "VND");
    assert_eq!(
        texts("1", "en").await,
        Some(("Shop \"A\" & <b>B</b>".into(), "Back at 5".into()))
    );
    assert_eq!(texts("1", "vi").await.unwrap().0, "Cửa hàng");
    assert_eq!(texts("1", "fr").await, None, "a language that is off gets no texts");
    events.assert_dispatched_where::<StoreInfoChanged>(|event| {
        event.store == "1"
            && event.fields
                == [
                    "logo",
                    "phone",
                    "email",
                    "time_active",
                    "address",
                    "language",
                    "currency",
                    "descriptions",
                ]
    });

    app.get(SCREEN)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("info.descriptions.vi.maintain_content", "<p>Đóng cửa</p>")
        .equals("info.language", "vi");
}

#[laravel::test(app = with_currencies)]
async fn one_refused_field_leaves_the_whole_website_unchanged(app: Application) {
    assert_test_database().await;
    let admin = site().await;
    for (change, field) in [
        (json!({"phone": "1".repeat(21)}), "phone"),
        (json!({"email": "nobody"}), "email"),
        (json!({"language": "fr"}), "language"),
        (json!({"currency": "EUR"}), "currency"),
        (json!({"logo": "https://cdn.example/logo.png"}), "logo"),
        (json!({"icon": format!("/data/logo/{OTHER}/a.png")}), "icon"),
        (json!({"domain": "not a domain"}), "domain"),
        (
            json!({"descriptions": {"en": {"name": "n".repeat(256)}}}),
            "descriptions.en.name",
        ),
    ] {
        let mut posted = form_with(json!({"address": "must not be saved"}));
        for (key, value) in change.as_object().unwrap() {
            posted[key] = value.clone();
        }
        app.post(SCREEN)
            .from(SCREEN)
            .acting_as(&admin)
            .json(&posted)
            .await
            .assert_invalid(&[field]);
        assert_eq!(column("1", "address").await, "", "{field}");
        assert_eq!(texts("1", "vi").await, None, "{field}");
    }
}

/// The picker of the three images hands over the address the library answered, so the library's `logo` folder of a
/// store must be the one its website information accepts — and no other store's.
#[laravel::test(app = with_currencies)]
async fn a_picture_uploaded_to_the_library_becomes_the_logo_of_its_own_store_only(app: Application) {
    assert_test_database().await;
    let _disk = storage::fake("media").expect("fake media disk");
    let admin = site().await;
    support::insert_store(OTHER, "other", "other.test").await;
    let main = support::media::uploaded(&app, &admin, &[("category", "logo")], "Logo.png").await;
    let other = support::media::uploaded(&app, &admin, &[("category", "logo"), ("store", OTHER)], "Logo.png").await;
    let (main, other) = (main["url"].as_str().unwrap(), other["url"].as_str().unwrap());
    assert!(other.starts_with(&format!("/data/logo/{OTHER}/")), "{other}");

    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(json!({"logo": main, "icon": main, "og_image": main}))
        .await
        .assert_redirect();
    for image in ["logo", "icon", "og_image"] {
        assert_eq!(column("1", image).await, main, "{image}");
    }
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(json!({"logo": other}))
        .await
        .assert_invalid(&["logo"]);

    let scope = AdminStore::of_many(StoreId::parse(OTHER).unwrap());
    let logo = |url: &str| StoreInfoInput {
        profile: BTreeMap::from([("logo", url.to_string())]),
        ..StoreInfoInput::default()
    };
    let fields = StoreInfoFields::default();
    store_info::save(&scope, &fields, &logo(other)).await.unwrap().unwrap();
    let refused = store_info::save(&scope, &fields, &logo(main))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(refused[0].field, "logo");
    assert_eq!(
        (column("1", "logo").await, column(OTHER, "logo").await),
        (main.into(), other.into())
    );
}

#[laravel::test(app = with_currencies)]
async fn a_new_site_keeps_its_shipped_images_and_a_choice_switched_off_since(app: Application) {
    assert_test_database().await;
    let admin = site().await;
    db::query!("UPDATE gp247_admin_store SET currency = 'OLD', language = 'fr' WHERE id = '1'")
        .update()
        .await
        .unwrap();
    app.get(SCREEN)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("currencies.0", json!({"value": "OLD", "label": "OLD"}));
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(form_with(json!({"phone": "123", "currency": "OLD", "language": "fr"})))
        .await
        .assert_redirect();
    assert_eq!(column("1", "phone").await, "123");
    assert_eq!(column("1", "logo").await, "/s-cart/logo.png");
    assert_eq!(column("1", "currency").await, "OLD");
}

#[laravel::test(app = support::create)]
async fn a_site_without_the_shop_has_no_currency_choice_and_keeps_its_currency(app: Application) {
    assert_test_database().await;
    let admin = site().await;
    app.get(SCREEN)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("currencies", Value::Null);
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(form_with(json!({"currency": "EUR", "template": "Other"})))
        .await
        .assert_redirect();
    assert_eq!(column("1", "currency").await, "USD");
    assert_eq!(column("1", "template").await, "");
}

#[laravel::test(app = support::create)]
async fn a_domain_another_store_answers_on_is_refused_however_it_is_spelled(app: Application) {
    assert_test_database().await;
    let admin = site().await;
    support::insert_store(OTHER, "other", "other.test").await;
    for domain in ["other.test", "OTHER.test", "https://other.test/", "other.test:8080"] {
        app.post(SCREEN)
            .from(SCREEN)
            .acting_as(&admin)
            .json(form_with(json!({"domain": domain, "phone": "1"})))
            .await
            .assert_invalid(&["domain"]);
    }
    assert_eq!(column("1", "phone").await, "", "nothing is written");

    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(form_with(json!({"domain": "HTTPS://New.Test/"})))
        .await
        .assert_redirect();
    assert_eq!(column("1", "domain").await, "new.test");

    let mut without_domain = form();
    without_domain.as_object_mut().unwrap().remove("domain");
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(&without_domain)
        .await
        .assert_redirect();
    assert_eq!(
        column("1", "domain").await,
        "new.test",
        "a form without the field keeps it"
    );
}

#[laravel::test(app = support::create)]
async fn a_store_administrator_changes_only_their_own_store_and_never_its_domain(app: Application) {
    assert_test_database().await;
    let _admin = site().await;
    support::insert_store(OTHER, "other", "other.test").await;
    let scope = AdminStore::of_many(StoreId::parse(OTHER).unwrap());
    let fields = StoreInfoFields::default();
    let input = |domain: Option<&str>| StoreInfoInput {
        profile: BTreeMap::from([("phone", "555".to_string())]),
        by_administrator: true,
        domain: domain.map(str::to_string),
        descriptions: BTreeMap::from([("en".to_string(), BTreeMap::from([("name", "Other shop".to_string())]))]),
        ..StoreInfoInput::default()
    };

    let refused = store_info::save(&scope, &fields, &input(Some("main.test")))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (refused[0].field.as_str(), &refused[0].rule),
        ("domain", &StoreRule::AdministratorOnly)
    );
    assert_eq!(column(OTHER, "phone").await, "");

    store_info::save(&scope, &fields, &input(None)).await.unwrap().unwrap();
    assert_eq!(column(OTHER, "phone").await, "555");
    assert_eq!(column(OTHER, "domain").await, "other.test");
    assert_eq!(texts(OTHER, "en").await.unwrap().0, "Other shop");
    assert_eq!(column("1", "phone").await, "", "the main store is untouched");

    store_info::set_active(&scope, false).await.unwrap();
    assert_eq!((number(OTHER, "active").await, number("1", "active").await), (0, 1));
    drop(app);
}

#[laravel::test(app = support::create)]
async fn the_maintenance_switch_saves_at_once_and_changes_nothing_else(app: Application) {
    assert_test_database().await;
    let admin = site().await;
    let states = laravel::resolve::<StoreStates>().await.unwrap();
    assert!(!states.in_maintenance(&StoreId::root()).await);

    app.post(SWITCH)
        .from(SCREEN)
        .acting_as(&admin)
        .json(json!({"active": false, "phone": "999", "status": 0}))
        .await
        .assert_redirect();
    assert_eq!(number("1", "active").await, 0);
    assert_eq!(number("1", "status").await, 1, "the platform's lock is another matter");
    assert_eq!(column("1", "phone").await, "");
    assert!(
        states.in_maintenance(&StoreId::root()).await,
        "seen by the next request"
    );
    assert!(!states.in_maintenance(&StoreId::parse(OTHER).unwrap()).await);

    app.post(SWITCH)
        .from(SCREEN)
        .acting_as(&admin)
        .json(json!({"active": true}))
        .await
        .assert_redirect();
    assert_eq!(number("1", "active").await, 1);
    assert!(!states.in_maintenance(&StoreId::root()).await);
}

#[laravel::test(app = support::create)]
async fn a_lock_of_the_platform_is_neither_shown_nor_changed(app: Application) {
    assert_test_database().await;
    let admin = site().await;
    db::query!("UPDATE gp247_admin_store SET status = 0 WHERE id = '1'")
        .update()
        .await
        .unwrap();
    app.get(SCREEN)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .missing("info.status");
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .json(form_with(json!({"status": 1})))
        .await
        .assert_redirect();
    assert_eq!(number("1", "status").await, 0);
}

#[laravel::test(app = support::create)]
async fn only_administrators_who_may_manage_the_store_open_or_save_it(app: Application) {
    assert_test_database().await;
    site().await;
    app.get(SCREEN).await.assert_redirect();

    let nobody = support::staff("nobody").await;
    app.get(SCREEN).acting_as(&nobody).await.assert_forbidden();
    app.post(SWITCH)
        .acting_as(&nobody)
        .json(json!({"active": false}))
        .await
        .assert_forbidden();

    let viewer = support::staff("viewer").await;
    support::grant_role(&viewer, "view.all").await;
    app.get(SCREEN).acting_as(&viewer).await.assert_ok();
    app.post(SCREEN)
        .acting_as(&viewer)
        .json(form())
        .await
        .assert_forbidden();
    app.post(SWITCH)
        .acting_as(&viewer)
        .json(json!({"active": false}))
        .await
        .assert_forbidden();
    assert_eq!(number("1", "active").await, 1);

    let content = support::staff("content").await;
    support::grant_role(&content, "manager_content").await;
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&content)
        .json(form_with(json!({"phone": "42"})))
        .await
        .assert_redirect();
    assert_eq!(column("1", "phone").await, "42");
}

#[laravel::test(app = support::create)]
async fn managing_the_store_is_not_enough_to_change_its_domain(app: Application) {
    assert_test_database().await;
    site().await;
    let content = support::staff("content").await;
    support::grant_role(&content, "manager_content").await;
    app.get(SCREEN)
        .acting_as(&content)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canEditDomain", false);
    // WHY: links that set a customer's password start with the domain; whoever changes it receives them.
    for domain in ["evil.test", ""] {
        app.post(SCREEN)
            .from(SCREEN)
            .acting_as(&content)
            .json(json!({"domain": domain, "phone": "1"}))
            .await
            .assert_invalid(&["domain"]);
    }
    assert_eq!(column("1", "domain").await, "main.test");
    assert_eq!(column("1", "phone").await, "");
}

#[laravel::test(app = support::create)]
async fn a_page_opened_earlier_takes_back_nothing_saved_since(app: Application) {
    assert_test_database().await;
    let admin = site().await;
    let post = async |changes: Value| {
        app.post(SCREEN)
            .from(SCREEN)
            .acting_as(&admin)
            .json(changes)
            .await
            .assert_redirect();
    };
    post(json!({"address": "12 Main St", "descriptions": {"en": {"name": "Shop", "maintain_note": "Back at 5"}}}))
        .await;
    post(json!({"phone": "123", "descriptions": {"en": {"keyword": "mugs"}}})).await;
    assert_eq!(column("1", "phone").await, "123");
    assert_eq!(column("1", "address").await, "12 Main St");
    assert_eq!(column("1", "logo").await, "/s-cart/logo.png");
    assert_eq!(texts("1", "en").await, Some(("Shop".into(), "Back at 5".into())));

    post(json!({"address": "", "logo": null, "domain": ""})).await;
    assert_eq!(column("1", "address").await, "", "an emptied field is cleared");
    assert_eq!(column("1", "logo").await, "");
    assert_eq!(column("1", "domain").await, "");
    assert_eq!(column("1", "phone").await, "123");
}

#[laravel::test(app = support::create)]
async fn a_store_that_does_not_exist_is_not_found(app: Application) {
    assert_test_database().await;
    let _admin = site().await;
    let scope = AdminStore::of_many(StoreId::parse(OTHER).unwrap());
    assert!(store_info::find(&scope, &[]).await.unwrap().is_none());
    assert!(
        store_info::save(&scope, &StoreInfoFields::default(), &StoreInfoInput::default())
            .await
            .is_err()
    );
    assert!(store_info::set_active(&scope, false).await.is_err());
    drop(app);
}

/// The core on the database for competing requests.
fn create_concurrent() -> Application {
    let builder = Application::configure().with_providers(|providers| {
        providers.add(CoreServiceProvider);
    });
    guarded_concurrent_application(builder, env!("CARGO_MANIFEST_DIR")).create()
}

#[laravel::test(app = create_concurrent)]
async fn two_stores_asking_for_one_domain_at_the_same_moment_cannot_both_get_it(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let clean = async || {
        assert_test_database().await;
        db::query!("DELETE FROM gp247_admin_store WHERE id IN ('1', {OTHER})")
            .delete()
            .await
            .expect("remove the stores of the run");
    };
    clean().await;
    support::insert_store("1", "b2d-main", "main.test").await;
    support::insert_store(OTHER, "b2d-other", "other.test").await;
    let ask = |domain: String| async move {
        let input = StoreInfoInput {
            by_administrator: true,
            domain: Some(domain),
            ..StoreInfoInput::default()
        };
        store_info::save(&AdminStore::root(), &StoreInfoFields::default(), &input)
            .await
            .expect("save")
            .is_ok()
    };
    // WHY a direct write for the other store: only the root store's administrators change a domain, so its rival here
    // is whoever creates or edits stores (the multi-store plugin), under the same lock.
    let rival = |domain: String| async move {
        db::transaction(async |_| {
            db::query!("SELECT pg_advisory_xact_lock(hashtextextended('gp247-store-domain', 0))")
                .select()
                .await?;
            let taken = db::query!("SELECT id FROM gp247_admin_store WHERE domain = {domain}")
                .scalar::<String>()
                .await?
                .is_some();
            if !taken {
                db::query!("UPDATE gp247_admin_store SET domain = {domain} WHERE id = {OTHER}")
                    .update()
                    .await?;
            }
            Ok(!taken)
        })
        .await
        .expect("rival")
    };
    let mut both = Vec::new();
    for round in 0..12 {
        let domain = format!("raced-{round}.test");
        let (first, second) = (
            laravel::task::spawn(ask(domain.clone())),
            laravel::task::spawn(rival(domain.clone())),
        );
        if first.await.expect("root") == second.await.expect("rival") {
            both.push(domain);
        }
    }
    clean().await;
    assert!(both.is_empty(), "exactly one store gets each domain: {both:?}");
}
