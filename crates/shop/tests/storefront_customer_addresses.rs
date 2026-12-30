//! Feature-Test: a customer keeps their own profile and address book; the store decides which fields exist, one
//! address is the default, the last one stays and nobody reaches an address of anyone else.
// @aidlc-unit storefront
// @aidlc-story US-LW-checkout-city-district
// @aidlc-story US-LW-customer-address-add
// @aidlc-adr ADR-storefront-checkout-account-php-deviations

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use support::customer::{customer, customers_ready, signed_in};
use support::storefront::setting;

/// Ids of the addresses of customer `id`, the default first.
async fn book(id: &str) -> Vec<String> {
    db::query!(
        "SELECT address.id FROM gp247_shop_customer_address AS address
         JOIN gp247_shop_customer AS customer ON customer.id = address.customer_id
         WHERE customer.id = {id} ORDER BY (address.id = customer.address_id) DESC, address.id"
    )
    .select_as::<(String,)>()
    .await
    .unwrap()
    .into_iter()
    .map(|row| row.0)
    .collect()
}

/// The form of an address on `street`.
fn address(street: &str) -> Vec<(&'static str, String)> {
    vec![
        ("first_name", "Ana".into()),
        ("last_name", "Lee".into()),
        ("phone", "0901234567".into()),
        ("address1", street.into()),
        ("country", "US".into()),
    ]
}

/// Addresses are added, changed, made the default and deleted; the default moves and the last one stays.
#[laravel::test(app = support::customer::create)]
async fn a_customer_keeps_an_address_book(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let first = book(&id).await.remove(0);
    let visit = signed_in(&app, "ana@example.com").await;

    app.get("/customer/add-address")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see(r#"data-testid="storefront-address-form""#);
    let mut second = address("2 Lake View");
    second.push(("is_default", "1".into()));
    app.post("/customer/add-address")
        .with_cookies_from(&visit)
        .form(second)
        .await
        .assert_status(303)
        .assert_session_missing("gp247_storefront_form");
    let rows = book(&id).await;
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0], first, "the new address is the default");

    app.get(format!("/customer/update-address/{first}"))
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see(r#"value="1 Main St""#);
    app.post(format!("/customer/update-address/{first}"))
        .with_cookies_from(&visit)
        .form(address("9 Hill Road"))
        .await
        .assert_status(303);
    app.get("/customer/address-list")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see("9 Hill Road")
        .assert_see("2 Lake View")
        .assert_dont_see("1 Main St");

    app.post("/customer/delete-address")
        .with_cookies_from(&visit)
        .form([("id", rows[0].as_str())])
        .await
        .assert_status(303);
    assert_eq!(book(&id).await, vec![first.clone()]);
    let kept = app
        .post("/customer/delete-address")
        .with_cookies_from(&visit)
        .form([("id", first.as_str())])
        .await;
    kept.assert_status(303);
    app.get("/customer/address-list")
        .with_cookies_from(&kept)
        .await
        .assert_see("last address");
    assert_eq!(book(&id).await, vec![first.clone()]);
    let default = db::query!("SELECT address_id FROM gp247_shop_customer WHERE id = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(default, Some(first), "the default moved to the one left");
}

/// An address of someone else is not there: not to read, change or delete.
#[laravel::test(app = support::customer::create)]
async fn an_address_of_someone_else_is_not_there(app: Application) {
    customers_ready().await;
    customer("ana@example.com").await;
    let bob = customer("bob@example.com").await;
    let theirs = book(&bob).await.remove(0);
    let visit = signed_in(&app, "ana@example.com").await;

    app.get(format!("/customer/update-address/{theirs}"))
        .with_cookies_from(&visit)
        .await
        .assert_not_found();
    app.post(format!("/customer/update-address/{theirs}"))
        .with_cookies_from(&visit)
        .form(address("Stolen"))
        .await
        .assert_not_found();
    app.post("/customer/delete-address")
        .with_cookies_from(&visit)
        .form([("id", theirs.as_str())])
        .await
        .assert_not_found();
    assert_eq!(book(&bob).await, vec![theirs]);
}

/// A field the store requires is asked for in the address book and the profile, and what was typed comes back.
#[laravel::test(app = support::customer::create)]
async fn a_required_district_is_asked_everywhere(app: Application) {
    customers_ready().await;
    setting("customer_district", "1").await;
    setting("customer_district_required", "1").await;
    let id = customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;

    let refused = app
        .post("/customer/add-address")
        .with_cookies_from(&visit)
        .form(address("2 Lake View"))
        .await;
    app.get("/customer/add-address")
        .with_cookies_from(&refused)
        .await
        .assert_see(r#"data-testid="storefront-address-address-district-error""#)
        .assert_see(r#"value="2 Lake View""#);
    assert_eq!(book(&id).await.len(), 1);

    let refused = app
        .post("/customer/change_infomation")
        .with_cookies_from(&visit)
        .form(address("3 Sea Street"))
        .await;
    app.get("/customer/change-infomation")
        .with_cookies_from(&refused)
        .await
        .assert_see(r#"data-testid="storefront-profile-address-district-error""#);
    let mut complete = address("3 Sea Street");
    complete.push(("district", "Ba Dinh".into()));
    app.post("/customer/change_infomation")
        .with_cookies_from(&visit)
        .form(complete)
        .await
        .assert_session_missing("gp247_storefront_form");
    let saved = db::query!("SELECT address1 || '/' || district FROM gp247_shop_customer WHERE id = {id}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(saved.as_deref(), Some("3 Sea Street/Ba Dinh"));
}

/// The profile form cannot change what the customer signs in with or what the shopkeeper decides.
#[laravel::test(app = support::customer::create)]
async fn the_profile_form_changes_nothing_else(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let mut fields = address("3 Sea Street");
    fields[0].1 = "Anna".into();
    fields.extend([
        ("email", "taken@example.com".to_string()),
        ("status", "0".to_string()),
        ("group", "9".to_string()),
        ("password", "Injected-horse-1".to_string()),
        ("password_confirmation", "Injected-horse-1".to_string()),
    ]);

    let done = app
        .post("/customer/change_infomation")
        .with_cookies_from(&visit)
        .form(fields)
        .await;

    done.assert_status(303).assert_session_missing("gp247_storefront_form");
    let (name, email, status) = db::query!("SELECT first_name, email, status FROM gp247_shop_customer WHERE id = {id}")
        .select_one_as::<(String, String, i16)>()
        .await
        .unwrap()
        .unwrap();
    assert_eq!((name.as_str(), email.as_str(), status), ("Anna", "ana@example.com", 1));
    signed_in(&app, "ana@example.com").await;
}

/// Defines custom customer field `code` of kind `option`.
async fn custom_field(code: &str, option: &str, choices: &str) {
    let id = format!("CF-b12b-{code}");
    db::query!(
        "INSERT INTO gp247_admin_custom_field (id, type, code, name, required, status, option, \"default\")
         VALUES ({id}, 'gp247_shop_customer', {code}, {code}, 1, 1, {option}, {choices})"
    )
    .insert()
    .await
    .unwrap();
}

/// The shop's own fields are drawn by their kind: ticked boxes stay ticked when the customer saves something else, none
/// ticked is an answer too, and a stored secret is neither shown nor asked for again.
#[laravel::test(app = support::customer::create)]
async fn the_shops_own_fields_keep_their_answers(app: Application) {
    customers_ready().await;
    custom_field("hobby", "checkbox", r#"{"tea":"Tea","art":"Art","run":"Running"}"#).await;
    custom_field("notes", "textarea", "").await;
    custom_field("pin", "password", "").await;
    let id = customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let mut fields = address("3 Sea Street");
    fields.extend([
        ("custom_fields[hobby][]", String::new()),
        ("custom_fields[hobby][]", "tea".to_string()),
        ("custom_fields[hobby][]", "run".to_string()),
        ("custom_fields[notes]", "Ring twice".to_string()),
        ("custom_fields[pin]", "4321-secret".to_string()),
    ]);
    app.post("/customer/change_infomation")
        .with_cookies_from(&visit)
        .form(fields)
        .await
        .assert_session_missing("gp247_storefront_form");

    let page = app.get("/customer/change-infomation").with_cookies_from(&visit).await;
    page.assert_ok()
        .assert_see(r#"name="custom_fields[hobby][]" value="tea" checked"#)
        .assert_see(r#"name="custom_fields[hobby][]" value="run" checked"#)
        .assert_see(r#"name="custom_fields[hobby][]" value="art" data-testid"#)
        .assert_see("Ring twice</textarea>")
        .assert_dont_see("4321-secret");

    let mut refused = address("3 Sea Street");
    refused[0].1 = String::new();
    refused.extend([
        ("custom_fields[hobby][]", String::new()),
        ("custom_fields[hobby][]", "art".to_string()),
        ("custom_fields[notes]", "Ring once".to_string()),
        ("custom_fields[pin]", "9876-secret".to_string()),
    ]);
    let again = app
        .post("/customer/change_infomation")
        .with_cookies_from(&visit)
        .form(refused)
        .await;
    let kept = again
        .session("gp247_storefront_form")
        .map(|form| form.to_string())
        .unwrap_or_default();
    assert!(kept.contains("Ring once") && !kept.contains("9876-secret"), "{kept}");
    app.get("/customer/change-infomation")
        .with_cookies_from(&again)
        .await
        .assert_see(r#"name="custom_fields[hobby][]" value="art" checked"#)
        .assert_dont_see("9876-secret");
    let stored = db::query!(
        "SELECT text FROM gp247_admin_custom_field_detail WHERE custom_field_id = 'CF-b12b-hobby' AND rel_id = {id}"
    )
    .scalar::<String>()
    .await
    .unwrap();
    assert_eq!(stored.as_deref(), Some("tea,run"));
}

/// A customer whose country nobody asked for has none on record, rather than a country of somebody's choice.
#[laravel::test(app = support::customer::create)]
async fn an_unknown_country_stays_unknown(app: Application) {
    customers_ready().await;
    setting("customer_country", "0").await;
    setting("customer_country_required", "0").await;
    let id = customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let mut fields = address("2 Lake View");
    fields.retain(|(name, _)| *name != "country");

    app.post("/customer/add-address")
        .with_cookies_from(&visit)
        .form(fields)
        .await
        .assert_session_missing("gp247_storefront_form");

    let country = db::query!(
        "SELECT COALESCE(country, '-') FROM gp247_shop_customer_address WHERE customer_id = {id} AND address1 = '2 Lake View'"
    )
    .scalar::<String>()
    .await
    .unwrap();
    assert_eq!(country.as_deref(), Some("-"));
}

/// Phonetic names are kept with the address when the store asks for them.
#[laravel::test(app = support::customer::create)]
async fn phonetic_names_belong_to_the_address(app: Application) {
    customers_ready().await;
    setting("customer_name_kana", "1").await;
    let id = customer("ana@example.com").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let mut fields = address("2 Lake View");
    fields.extend([
        ("first_name_kana", "アナ".to_string()),
        ("last_name_kana", "リー".to_string()),
    ]);

    app.post("/customer/add-address")
        .with_cookies_from(&visit)
        .form(fields)
        .await
        .assert_session_missing("gp247_storefront_form");

    let kana = db::query!(
        "SELECT first_name_kana || '/' || last_name_kana FROM gp247_shop_customer_address
         WHERE customer_id = {id} AND address1 = '2 Lake View'"
    )
    .scalar::<String>()
    .await
    .unwrap();
    assert_eq!(kana.as_deref(), Some("アナ/リー"));
}

/// A customer keeps at most fifty addresses; the fifty-first is refused, the ones they have can still be changed.
#[laravel::test(app = support::customer::create)]
async fn an_address_book_is_full_at_fifty(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let first = book(&id).await.remove(0);
    db::query!(
        "INSERT INTO gp247_shop_customer_address (id, customer_id, first_name, country, created_at, updated_at)
         SELECT 'CAD-FULL-' || n, {id}, 'Ana', 'US', LOCALTIMESTAMP(0), LOCALTIMESTAMP(0) FROM generate_series(1, 48) AS n"
    )
    .insert()
    .await
    .unwrap();
    let visit = signed_in(&app, "ana@example.com").await;
    let add = async || {
        app.post("/customer/add-address")
            .with_cookies_from(&visit)
            .form(address("50 Lake View"))
            .await
    };
    add()
        .await
        .assert_status(303)
        .assert_session_missing("gp247_storefront_form");
    assert_eq!(book(&id).await.len(), 50);
    add()
        .await
        .assert_session_present("gp247_storefront_form.errors.first_name");
    assert_eq!(book(&id).await.len(), 50);
    app.post(format!("/customer/update-address/{first}"))
        .with_cookies_from(&visit)
        .form(address("9 Hill Road"))
        .await
        .assert_status(303);
    let street = db::query!("SELECT address1 FROM gp247_shop_customer_address WHERE id = {first}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(
        street.as_deref(),
        Some("9 Hill Road"),
        "one they have can still be changed"
    );
}
