//! Feature-Test: the Customer screens — a profile follows the settings of the store owning the customer, blanks
//! clear optional fields, a password is hashed and never sent back, another store sees nothing, events carry no
//! personal data, and a customer is deleted with everything held about them unless orders still do.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-story US-SADM-address-city-district
// @aidlc-adr ADR-shop-admin-customer-write-service

mod support;

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::config_form::save as save_settings;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::kernel::{Locale, StoreId};
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::context::Actor;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::customer::{
    self, CustomerCreated, CustomerPasswordChanged, CustomerSave, CustomerUpdated,
};
use gp247_shop::shop_admin::application::shop_config::{Choices, spec};
use gp247_shop::shop_admin::domain::customer_fields::CustomerInput;
use gp247_shop::shop_admin::domain::shop_settings::SettingsTab;
use laravel::db;
use laravel::event;
use laravel::hash;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, create_with_front, owner};

const CUSTOMERS: &str = "/gp247_admin/customer";
const SHOP_CONFIG: &str = "/gp247_admin/shop_config/customer";
const OTHER_STORE: &str = "STO-01JZB8C0000000000000000002";

/// A stored customer, as far as the tests look.
#[derive(Debug, db::FromRow)]
struct Stored {
    id: String,
    email: Option<String>,
    company: Option<String>,
    sex: Option<i16>,
    password: Option<String>,
    address_id: String,
    store_id: String,
}

/// The customer whose first name is `first_name`.
async fn stored(first_name: &str) -> Vec<Stored> {
    db::query!(
        "SELECT id, email, company, sex, password, address_id, store_id
         FROM gp247_shop_customer WHERE first_name = {first_name} ORDER BY id"
    )
    .select_as()
    .await
    .expect("read customers")
}

/// How many rows of `table` reference customer `id` through `column`.
async fn count(sql_table: &str, id: &str) -> i64 {
    let sql = match sql_table {
        "addresses" => db::query!("SELECT COUNT(*) FROM gp247_shop_customer_address WHERE customer_id = {id}"),
        "values" => db::query!("SELECT COUNT(*) FROM gp247_admin_custom_field_detail WHERE rel_id = {id}"),
        _ => db::query!("SELECT COUNT(*) FROM gp247_shop_customer WHERE id = {id}"),
    };
    sql.scalar::<i64>().await.expect("count").unwrap_or(0)
}

/// Switches customer settings of the root store's base through the shop settings screen.
async fn settings(app: &Application, admin: &gp247_core::admin_shell::AdminUser, values: serde_json::Value) {
    app.post(SHOP_CONFIG)
        .acting_as(admin)
        .json(json!({ "values": values }))
        .await
        .assert_redirect();
}

/// A service input with the given profile and first address line.
fn input(profile: CustomerInput, address1: &str) -> CustomerSave {
    CustomerSave {
        profile,
        address: BTreeMap::from([("address1".to_string(), address1.to_string())]),
        custom_fields: BTreeMap::new(),
        password: None,
        password_confirmation: None,
        password_hash: None,
        locale: Locale::fallback(),
    }
}

/// A profile named `first_name`.
fn named(first_name: &str) -> CustomerInput {
    CustomerInput {
        first_name: first_name.into(),
        status: "1".into(),
        ..CustomerInput::default()
    }
}

/// Two customers may have no e-mail; each gets a default address from the form.
#[laravel::test(app = create)]
async fn customers_without_an_email_can_coexist_and_get_a_default_address(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    for _ in 0..2 {
        app.post(CUSTOMERS)
            .acting_as(&owner)
            .json(json!({ "first_name": "Lan", "email": "", "status": "1", "address": { "address1": "12 Hang Bai" } }))
            .await
            .assert_redirect();
    }
    let rows = stored("Lan").await;
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter().all(|row| row.email.is_none()),
        "a blank e-mail is stored as NULL"
    );
    assert!(rows[0].id.starts_with("CUS-") && rows[0].address_id.starts_with("CAD-"));
    assert_eq!(rows[0].store_id, "1");
    assert_eq!(count("addresses", &rows[0].id).await, 1);
    let address = rows[0].address_id.as_str();
    let line: Option<String> = db::query!("SELECT address1 FROM gp247_shop_customer_address WHERE id = {address}")
        .scalar()
        .await
        .expect("address");
    assert_eq!(line.as_deref(), Some("12 Hang Bai"));

    let page = app
        .get(format!("{CUSTOMERS}/edit/{}", rows[0].id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::customer/CustomerForm");
    page.equals("record.firstName", "Lan").has_count("addresses", 1);
    let list = app.get(CUSTOMERS).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_shop_page(&list, "shop::customer/Customers");
    list.has_count("rows.data", 2);
}

/// A used e-mail, a missing required phone and a missing first address line are refused field by field.
#[laravel::test(app = create)]
async fn a_used_email_and_missing_required_fields_are_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    settings(
        &app,
        &owner,
        json!({ "customer_phone": "1", "customer_phone_required": "1" }),
    )
    .await;
    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(json!({
            "first_name": "Minh", "email": "Minh@Example.test", "phone": "0912345678", "status": "1",
            "address": { "address1": "1 Le Loi" },
        }))
        .await
        .assert_redirect();

    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(json!({ "first_name": "", "email": "minh@example.test", "phone": "", "status": "1", "address": {} }))
        .await
        .assert_invalid(&["first_name", "email", "phone", "address.address1"]);
    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(json!({
            "first_name": "Hoa", "email": "not-an-email", "phone": "12345", "status": "1",
            "address": { "address1": "2 Le Loi" },
        }))
        .await
        .assert_invalid(&["email", "phone"]);
    assert!(stored("Hoa").await.is_empty());
}

/// A blank optional field is cleared, `0` is a sex code, and a field the store switched off keeps its value.
#[laravel::test(app = create)]
async fn blank_fields_clear_and_switched_off_fields_keep_their_values(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    settings(&app, &owner, json!({ "customer_company": "1", "customer_sex": "1" })).await;
    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(json!({
            "first_name": "Thu", "company": "Acme", "sex": "0", "status": "1", "address": { "address1": "3 Tran Phu" },
        }))
        .await
        .assert_redirect();
    let row = stored("Thu").await.remove(0);
    assert_eq!((row.company.as_deref(), row.sex), (Some("Acme"), Some(0)));

    let edit = format!("{CUSTOMERS}/edit/{}", row.id);
    app.post(&edit)
        .acting_as(&owner)
        .json(json!({ "first_name": "Thu", "company": "", "sex": "1", "status": "1", "address": { "address1": "3 Tran Phu" } }))
        .await
        .assert_redirect();
    let row = stored("Thu").await.remove(0);
    assert_eq!((row.company, row.sex), (None, Some(1)), "a blank company is cleared");

    settings(&app, &owner, json!({ "customer_sex": "0" })).await;
    app.post(&edit)
        .acting_as(&owner)
        .json(json!({ "first_name": "Thu", "sex": "2", "status": "1", "address": { "address1": "3 Tran Phu" } }))
        .await
        .assert_redirect();
    assert_eq!(
        stored("Thu").await.remove(0).sex,
        Some(1),
        "a switched-off field is not written"
    );
}

/// A password must be confirmed and follow the customers' policy; it is stored hashed and never sent to a page.
#[laravel::test(app = create)]
async fn a_password_is_confirmed_hashed_and_never_sent_back(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let form = |password: &str, again: &str| {
        json!({
            "first_name": "Quang", "status": "1", "address": { "address1": "4 Hai Ba Trung" },
            "password": password, "password_confirmation": again,
        })
    };
    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(form("Correct-Horse-9", "Correct-Horse-8"))
        .await
        .assert_invalid(&["password_confirmation"]);
    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(form("short", "short"))
        .await
        .assert_invalid(&["password"]);
    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(form("Correct-Horse-9", "Correct-Horse-9"))
        .await
        .assert_redirect();
    let row = stored("Quang").await.remove(0);
    let stored_hash = row.password.clone().expect("a hash is stored");
    assert!(stored_hash.starts_with("$2"), "bcrypt");
    assert!(hash::check("Correct-Horse-9", &stored_hash).await);

    let page = app
        .get(format!("{CUSTOMERS}/edit/{}", row.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let props = serde_json::to_string(&page.page().props).expect("props");
    assert!(
        !props.contains(&stored_hash) && !props.contains("\"password\""),
        "no hash on the page"
    );

    app.post(format!("{CUSTOMERS}/edit/{}", row.id))
        .acting_as(&owner)
        .json(json!({ "first_name": "Quang", "status": "0", "address": { "address1": "4 Hai Ba Trung" }, "password": "" }))
        .await
        .assert_redirect();
    assert_eq!(
        stored("Quang").await.remove(0).password,
        Some(stored_hash),
        "a blank password keeps the stored one"
    );
}

/// The fields required are those of the store owning the customer, not of whoever is signed in.
#[laravel::test(app = create)]
async fn the_settings_of_the_owning_store_decide_the_fields(_app: Application) {
    assert_test_database().await;
    let other = StoreId::parse(OTHER_STORE).expect("store");
    save_settings(
        &spec(SettingsTab::Customer, &Choices::default()),
        &AdminStore::of_many(other.clone()),
        &BTreeMap::from([
            ("customer_phone".to_string(), "1".to_string()),
            ("customer_phone_required".to_string(), "1".to_string()),
        ]),
        &[],
    )
    .await
    .expect("save")
    .expect("accepted");

    let in_other = WriteContext::import(other.clone());
    let refused = customer::save(&in_other, None, &input(named("Binh"), "5 Nguyen Hue"))
        .await
        .expect("save")
        .expect_err("phone required in that store");
    assert_eq!(refused[0].field, "phone");
    let in_root = WriteContext::import(StoreId::root());
    let id = customer::save(&in_root, None, &input(named("Binh"), "5 Nguyen Hue"))
        .await
        .expect("save")
        .expect("no phone needed in the root store");

    assert!(
        customer::find(&id, &Some(other.clone())).await.expect("find").is_none(),
        "another store sees nothing"
    );
    let foreign = customer::save(&in_other, Some(&id), &input(named("Binh"), "5 Nguyen Hue"))
        .await
        .expect("save")
        .expect_err("another store cannot change it");
    assert_eq!(foreign[0].field, "store_id");
    assert_eq!(
        customer::delete(std::slice::from_ref(&id), &Some(other))
            .await
            .expect("delete"),
        Ok(0)
    );
    assert_eq!(count("customers", &id).await, 1);
}

/// An import may bring a bcrypt hash; a form may not, and nothing else is accepted as a hash.
#[laravel::test(app = create)]
async fn only_an_import_brings_a_ready_made_bcrypt_hash(_app: Application) {
    assert_test_database().await;
    // WHY: a hash as another shop made it, at the cost S-Cart PHP uses; the test hasher works at a lower cost,
    // which an import refuses.
    let ready = "$2y$10$92IXUNpkjO0rOQ5byMi.Ye4oKoEa3Ro9llC/.og/at2.uheWG/igi".to_string();
    let weak_cost = hash::make("Correct-Horse-9").await.expect("hash").0;
    let mut with_hash = input(named("Imported"), "6 Ly Thai To");
    with_hash.password_hash = Some(ready.clone());
    let admin = WriteContext::admin(StoreId::root(), "AU-owner", true);
    let refused = customer::save(&admin, None, &with_hash)
        .await
        .expect("save")
        .expect_err("a form cannot");
    assert_eq!(refused[0].field, "password_hash");

    let import = WriteContext::import(StoreId::root());
    customer::save(&import, None, &with_hash)
        .await
        .expect("save")
        .expect("an import can");
    assert_eq!(stored("Imported").await.remove(0).password, Some(ready));
    with_hash.profile.first_name = "Plain".into();
    for weak in [
        weak_cost.as_str(),
        "plain-text",
        "$2y$04$abcdefghijklmnopqrstuuJ8Zq0iV9d1C0bOZcLhA3pGmXoYF1b5e",
        "$2y$12$short",
    ] {
        with_hash.password_hash = Some(weak.into());
        assert!(
            customer::save(&import, None, &with_hash).await.expect("save").is_err(),
            "{weak}"
        );
    }
    assert!(stored("Plain").await.is_empty());
}

/// Events tell which fields changed, never their values.
#[laravel::test(app = create)]
async fn events_name_the_changed_fields_without_their_values(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    settings(&app, &owner, json!({ "customer_company": "1" })).await;
    let events = event::fake();
    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(json!({ "first_name": "Yen", "email": "yen@example.test", "status": "1", "address": { "address1": "7 Ba Trieu" } }))
        .await
        .assert_redirect();
    let row = stored("Yen").await.remove(0);
    events.assert_dispatched_where::<CustomerCreated>(|created| created.id == row.id && created.status == 1);

    app.post(format!("{CUSTOMERS}/edit/{}", row.id))
        .acting_as(&owner)
        .json(json!({
            "first_name": "Yen", "email": "yen@example.test", "company": "Secret Co", "status": "1",
            "address": { "address1": "7 Ba Trieu" }, "password": "Correct-Horse-9", "password_confirmation": "Correct-Horse-9",
        }))
        .await
        .assert_redirect();
    events.assert_dispatched_where::<CustomerUpdated>(|updated| {
        updated.id == row.id && updated.fields == ["company"] && !format!("{updated:?}").contains("Secret Co")
    });
    events.assert_dispatched_where::<CustomerPasswordChanged>(|changed| {
        changed.id == row.id && changed.by == Actor::Admin("AU-owner".into())
    });
    let record = customer::find(&row.id, &None).await.expect("find").expect("customer");
    let printed = format!("{record:?}");
    assert!(
        printed.contains(&row.id) && !printed.contains("yen@example.test"),
        "debug output: {printed}"
    );
}

/// A customer with orders cannot be deleted; without orders, the profile, the address book, the custom field
/// values and the newsletter subscription go together.
#[laravel::test(app = create_with_front)]
async fn a_customer_is_deleted_with_everything_held_about_them_unless_orders_remain(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    db::query!(
        "INSERT INTO gp247_admin_custom_field (id, type, code, name, required, status, option)
         VALUES ('CF-b8c-note', 'gp247_shop_customer', 'note', 'Note', 0, 1, 'text')"
    )
    .insert()
    .await
    .expect("define custom field");
    app.post(CUSTOMERS)
        .acting_as(&owner)
        .json(json!({
            "first_name": "Khoa", "email": "khoa@example.test", "status": "1", "address": { "address1": "8 Pho Hue" },
            "custom_fields": { "note": "prefers evening delivery" },
        }))
        .await
        .assert_redirect();
    let row = stored("Khoa").await.remove(0);
    let id = row.id.as_str();
    assert_eq!(count("values", id).await, 1);
    db::query!(
        "INSERT INTO gp247_front_subscribe (id, email, status, store_id) VALUES ('SUB-b8c-1', 'Khoa@example.test', 1, '1')"
    )
    .insert()
    .await
    .expect("subscribe");
    db::query!(
        "INSERT INTO gp247_shop_order (id, customer_id, currency, first_name, store_id)
         VALUES ('ODR-B8C-9', {id}, 'USD', 'Khoa', '1')"
    )
    .insert()
    .await
    .expect("order");

    app.post(format!("{CUSTOMERS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id] }))
        .await
        .assert_invalid(&["ids"]);
    assert_eq!(
        count("customers", id).await,
        1,
        "nothing is deleted while an order holds the customer"
    );
    let page = app
        .get(format!("{CUSTOMERS}/edit/{id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("deletion.orders", 1).equals("deletion.subscriptions", 1);

    db::query!("DELETE FROM gp247_shop_order WHERE id = 'ODR-B8C-9'")
        .delete()
        .await
        .expect("close order");
    app.post(format!("{CUSTOMERS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id] }))
        .await
        .assert_redirect();
    assert_eq!(count("customers", id).await, 0);
    assert_eq!(count("addresses", id).await, 0);
    assert_eq!(count("values", id).await, 0);
    let subscribed = db::query!("SELECT COUNT(*) FROM gp247_front_subscribe WHERE id = 'SUB-b8c-1'")
        .scalar::<i64>()
        .await
        .expect("count");
    assert_eq!(subscribed, Some(0));
}
