//! Feature-Test: the address book of a customer — addresses are added and edited with the store's address rules,
//! one is the default, the default moves when it is deleted, the last address stays, and an address of another
//! customer cannot be touched.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-address-city-district
// @aidlc-adr ADR-shop-admin-customer-write-service

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{create, owner};

const CUSTOMERS: &str = "/gp247_admin/customer";
const SHOP_CONFIG: &str = "/gp247_admin/shop_config/customer";

/// Creates a customer through the screen and returns `(id, default address id)`.
async fn customer(app: &Application, admin: &gp247_core::admin_shell::AdminUser, first_name: &str) -> (String, String) {
    app.post(CUSTOMERS)
        .acting_as(admin)
        .json(json!({ "first_name": first_name, "status": "1", "address": { "address1": "1 First Street" } }))
        .await
        .assert_redirect();
    db::query!("SELECT id, address_id FROM gp247_shop_customer WHERE first_name = {first_name}")
        .select_one_as::<(String, String)>()
        .await
        .expect("read customer")
        .expect("customer saved")
}

/// Ids of the addresses of customer `id`, oldest first.
async fn addresses(id: &str) -> Vec<String> {
    db::query!("SELECT id FROM gp247_shop_customer_address WHERE customer_id = {id} ORDER BY id")
        .select_as::<(String,)>()
        .await
        .expect("read addresses")
        .into_iter()
        .map(|row| row.0)
        .collect()
}

/// The default address of customer `id`.
async fn default_of(id: &str) -> String {
    db::query!("SELECT address_id FROM gp247_shop_customer WHERE id = {id}")
        .scalar::<String>()
        .await
        .expect("read default")
        .expect("customer")
}

/// An address is added and edited, shown in the book, and any address can become the default.
#[laravel::test(app = create)]
async fn an_administrator_adds_edits_and_chooses_the_default_address(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let (id, first) = customer(&app, &owner, "Lan").await;
    let book = format!("{CUSTOMERS}/edit/{id}/address");

    app.post(&book)
        .acting_as(&owner)
        .json(json!({ "first_name": "Lan (office)", "address": { "address1": "2 Second Street" } }))
        .await
        .assert_redirect();
    let ids = addresses(&id).await;
    assert_eq!(ids.len(), 2);
    let second = ids
        .iter()
        .find(|address| **address != first)
        .expect("new address")
        .clone();
    assert!(second.starts_with("CAD-"));
    assert_eq!(
        default_of(&id).await,
        first,
        "adding an address does not move the default"
    );

    app.post(format!("{book}/{second}"))
        .acting_as(&owner)
        .json(json!({ "first_name": "Lan (office)", "address": { "address1": "2 Second Street, floor 3" } }))
        .await
        .assert_redirect();
    let line: Option<String> = db::query!("SELECT address1 FROM gp247_shop_customer_address WHERE id = {second}")
        .scalar()
        .await
        .expect("read address");
    assert_eq!(line.as_deref(), Some("2 Second Street, floor 3"));

    app.post(format!("{book}/{second}/default"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert_eq!(default_of(&id).await, second);

    let page = app
        .get(format!("{CUSTOMERS}/edit/{id}?address={second}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.has_count("addresses", 2)
        .equals("editingAddress.id", second.as_str())
        .equals("record.addressId", second.as_str());
}

/// Deleting the default address hands the default to the oldest remaining one; the last address cannot go.
#[laravel::test(app = create)]
async fn the_default_moves_when_deleted_and_the_last_address_stays(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let (id, first) = customer(&app, &owner, "Minh").await;
    let book = format!("{CUSTOMERS}/edit/{id}/address");
    app.post(&book)
        .acting_as(&owner)
        .json(json!({ "first_name": "Minh", "address": { "address1": "9 Other Road" } }))
        .await
        .assert_redirect();
    let second = addresses(&id)
        .await
        .into_iter()
        .find(|address| *address != first)
        .expect("second");

    app.post(format!("{book}/{first}/delete"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert_eq!(addresses(&id).await, vec![second.clone()]);
    assert_eq!(
        default_of(&id).await,
        second,
        "the remaining address becomes the default"
    );

    app.post(format!("{book}/{second}/delete"))
        .acting_as(&owner)
        .await
        .assert_invalid(&["id"]);
    assert_eq!(addresses(&id).await.len(), 1, "the last address stays");
}

/// The book follows the store's settings: a required city must be given, a last name only when it is required.
#[laravel::test(app = create)]
async fn the_book_follows_the_address_settings_of_the_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let (id, _) = customer(&app, &owner, "Hoa").await;
    app.post(SHOP_CONFIG)
        .acting_as(&owner)
        .json(json!({ "values": {
            "customer_city": "1", "customer_city_required": "1", "customer_lastname": "1", "customer_lastname_required": "0",
        } }))
        .await
        .assert_redirect();
    let book = format!("{CUSTOMERS}/edit/{id}/address");

    app.post(&book)
        .acting_as(&owner)
        .json(json!({ "first_name": "", "address": { "address1": "", "city": "" } }))
        .await
        .assert_invalid(&["first_name", "address.address1", "address.city"]);
    app.post(&book)
        .acting_as(&owner)
        .json(
            json!({ "first_name": "Hoa", "last_name": "", "address": { "address1": "5 Lake View", "city": "Ha Noi" } }),
        )
        .await
        .assert_redirect();
    assert_eq!(
        addresses(&id).await.len(),
        2,
        "a last name that is shown but optional may stay blank"
    );
}

/// An address is only reachable through its own customer.
#[laravel::test(app = create)]
async fn an_address_of_another_customer_cannot_be_touched(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let (lan, lan_address) = customer(&app, &owner, "Lan").await;
    let (minh, minh_address) = customer(&app, &owner, "Minh").await;
    let through_minh = format!("{CUSTOMERS}/edit/{minh}/address/{lan_address}");

    app.post(&through_minh)
        .acting_as(&owner)
        .json(json!({ "first_name": "Hijack", "address": { "address1": "X" } }))
        .await
        .assert_invalid(&["id"]);
    app.post(format!("{through_minh}/default"))
        .acting_as(&owner)
        .await
        .assert_invalid(&["id"]);
    app.post(format!("{through_minh}/delete"))
        .acting_as(&owner)
        .await
        .assert_invalid(&["id"]);
    assert_eq!(default_of(&minh).await, minh_address);
    assert_eq!(addresses(&lan).await, vec![lan_address]);
    app.post(format!("{CUSTOMERS}/edit/CUS-UNKNOWN/address"))
        .acting_as(&owner)
        .json(json!({ "first_name": "Nobody", "address": { "address1": "X" } }))
        .await
        .assert_not_found();
}
