//! Feature-Test: the site owner defines custom fields for the entities crates registered, and entity forms check,
//! keep, copy and clean their values whatever the kind.
// @aidlc-unit admin-shell
// @aidlc-story US-CMP-custom-field-hardening
// @aidlc-adr ADR-shop-admin-custom-field-seam

mod support;

use std::collections::BTreeMap;

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::admin_slots;
use gp247_core::admin_shell::application::custom_fields::{self, validate};
use gp247_core::admin_shell::domain::custom_field::{Submitted, ValueRule};
use gp247_core::admin_shell::domain::registry::CustomFieldEntity;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::config::{Config, Env};
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::model::create;
use laravel::testing::prelude::*;

const SCREEN: &str = "/gp247_admin/custom_field";
const PRODUCTS: &str = "gp247_shop_product";
const CUSTOMERS: &str = "gp247_shop_customer";

/// A crate whose products and customers carry custom fields.
struct ShopLikeProvider;

impl ServiceProvider for ShopLikeProvider {
    /// Declares the two entities.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config)
            .custom_field_entity(CustomFieldEntity::new(PRODUCTS, "admin.product.title"))
            .custom_field_entity(CustomFieldEntity::new(CUSTOMERS, "admin.customer.title"));
    }
}

/// Test application with the entities registered.
fn with_entities() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ShopLikeProvider);
        })
        .create()
}

/// The site owner (rolled back with the test).
async fn owner() -> AdminUser {
    support::seed_translations().await;
    let admin = create!(AdminUser {
        id: "AU-cf-owner",
        username: "cf-owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "cf-owner@example.test",
    })
    .await
    .expect("create administrator");
    support::grant_role(&admin, "administrator").await;
    admin
}

/// `(code, option, default)` of the definitions of `entity`, by code.
async fn definitions(entity: &str) -> Vec<(String, Option<String>, Option<String>)> {
    db::query!("SELECT code, option, \"default\" FROM gp247_admin_custom_field WHERE type = {entity} ORDER BY code")
        .select_as::<(String, Option<String>, Option<String>)>()
        .await
        .expect("read definitions")
}

/// Inserts a definition directly and returns its id.
async fn define(entity: &str, code: &str, option: &str, default: &str, required: bool, status: bool) -> String {
    let id = format!("CF-{code}-{entity}");
    let (required, status) = (i32::from(required), i32::from(status));
    db::query!(
        "INSERT INTO gp247_admin_custom_field (id, type, code, name, required, status, option, \"default\")
         VALUES ({id}, {entity}, {code}, {code}, {required}, {status}, {option}, {default})"
    )
    .insert()
    .await
    .expect("insert definition");
    id
}

/// Stored value of definition `field` for record `rel`.
async fn value(field: &str, rel: &str) -> Option<String> {
    db::query!("SELECT text FROM gp247_admin_custom_field_detail WHERE custom_field_id = {field} AND rel_id = {rel}")
        .scalar::<String>()
        .await
        .expect("read value")
}

/// One submitted text per code.
fn submit(pairs: &[(&str, &str)]) -> BTreeMap<String, Submitted> {
    pairs
        .iter()
        .map(|(code, value)| ((*code).to_string(), Submitted::One((*value).to_string())))
        .collect()
}

/// The owner adds a choice field for products: the code is slugged and the choices kept in typed order.
#[laravel::test(app = with_entities)]
async fn the_owner_defines_a_choice_field_for_products(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let page = app.get(SCREEN).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::custom_field/Index", env!("CARGO_MANIFEST_DIR"));
    page.equals("entities.0.value", CUSTOMERS)
        .equals("entities.1.value", PRODUCTS);

    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form([
            ("type", PRODUCTS),
            ("code", "Chất Liệu"),
            ("name", "Material"),
            ("option", "radio"),
            ("default", r#"{"wool":"Wool","cotton":"Cotton"}"#),
            ("required", "1"),
            ("status", "1"),
        ])
        .await
        .assert_redirect();
    assert_eq!(
        definitions(PRODUCTS).await,
        vec![(
            "chat-lieu".to_string(),
            Some("radio".to_string()),
            Some(r#"{"wool":"Wool","cotton":"Cotton"}"#.to_string())
        )]
    );

    let id: String = db::query!("SELECT id FROM gp247_admin_custom_field WHERE code = 'chat-lieu'")
        .scalar::<String>()
        .await
        .expect("read id")
        .expect("definition");
    app.get(format!("{SCREEN}?edit={id}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("editing.code", "chat-lieu")
        .equals("editMissing", false);
    let edited = |name: &'static str| {
        [
            ("type", PRODUCTS),
            ("code", "chat-lieu"),
            ("name", name),
            ("option", "radio"),
            ("default", r#"{"cotton":"Cotton","linen":"Linen"}"#),
            ("status", "1"),
        ]
    };
    app.post(format!("{SCREEN}/{id}"))
        .from(SCREEN)
        .acting_as(&admin)
        .form(edited("Fabric"))
        .await
        .assert_redirect();
    assert_eq!(
        definitions(PRODUCTS).await[0].2.as_deref(),
        Some(r#"{"cotton":"Cotton","linen":"Linen"}"#),
        "the edit replaces the choices in the order typed"
    );
    app.post(format!("{SCREEN}/{id}"))
        .from(SCREEN)
        .acting_as(&admin)
        .form(edited(""))
        .await
        .assert_redirect_back_with_errors(&["name"]);
    app.post(format!("{SCREEN}/CF-unknown"))
        .from(SCREEN)
        .acting_as(&admin)
        .form(edited("Fabric"))
        .await
        .assert_not_found();
}

/// A code is unique for its entity only, and only registered entities and well-formed choices are accepted.
#[laravel::test(app = with_entities)]
async fn a_definition_needs_a_free_code_a_registered_entity_and_valid_choices(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    define(PRODUCTS, "material", "text", "", false, true).await;

    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form([
            ("type", PRODUCTS),
            ("code", "Material"),
            ("name", "Again"),
            ("option", "text"),
        ])
        .await
        .assert_redirect_back_with_errors(&["code"]);
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form([
            ("type", CUSTOMERS),
            ("code", "material"),
            ("name", "Material"),
            ("option", "text"),
        ])
        .await
        .assert_redirect();
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form([
            ("type", "gp247_admin_user"),
            ("code", "x"),
            ("name", "X"),
            ("option", "text"),
        ])
        .await
        .assert_redirect_back_with_errors(&["type"]);
    app.post(SCREEN)
        .from(SCREEN)
        .acting_as(&admin)
        .form([
            ("type", PRODUCTS),
            ("code", "size"),
            ("name", "Size"),
            ("option", "select"),
            ("default", r#"{"s":"S","s":"Small"}"#),
        ])
        .await
        .assert_redirect_back_with_errors(&["default"]);
    assert_eq!(definitions(CUSTOMERS).await.len(), 1);
}

/// Deleting a definition removes the values every record held for it.
#[laravel::test(app = with_entities)]
async fn deleting_a_definition_removes_its_values(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    let field = define(PRODUCTS, "note", "text", "", false, true).await;
    db::transaction(async |_| {
        custom_fields::write(
            "PRD-1",
            &validate(PRODUCTS, &submit(&[("note", "fragile")]), None)
                .await?
                .expect("valid"),
        )
        .await
    })
    .await
    .expect("write value");
    assert_eq!(value(&field, "PRD-1").await.as_deref(), Some("fragile"));

    app.post(format!("{SCREEN}/delete"))
        .from(SCREEN)
        .acting_as(&admin)
        .json(serde_json::json!({ "ids": [field] }))
        .await
        .assert_redirect();
    assert!(definitions(PRODUCTS).await.is_empty());
    assert_eq!(value(&field, "PRD-1").await, None);
}

/// Values are checked by kind for every entity; a switched-off field keeps its value when the record is saved again.
#[laravel::test(app = with_entities)]
async fn values_are_checked_by_kind_and_switched_off_fields_keep_their_values(app: Application) {
    assert_test_database().await;
    let site = define(CUSTOMERS, "site", "url", "", false, true).await;
    let legacy = define(CUSTOMERS, "legacy", "text", "", false, true).await;
    define(CUSTOMERS, "size", "checkbox", r#"{"s":"S","m":"M"}"#, true, true).await;

    let refused = validate(
        CUSTOMERS,
        &submit(&[("site", "javascript:alert(1)"), ("size", "")]),
        None,
    )
    .await
    .expect("db")
    .expect_err("refused");
    let broken: Vec<(&str, ValueRule)> = refused
        .iter()
        .map(|problem| (problem.field.as_str(), problem.rule))
        .collect();
    assert!(broken.contains(&("custom_fields.site", ValueRule::NotAUrl)));
    assert!(broken.contains(&("custom_fields.size", ValueRule::Required)));
    // WHY: the catalog in memory is refreshed by a request; open the screen once so the labels just seeded load.
    let admin = owner().await;
    app.get(SCREEN).acting_as(&admin).await.assert_ok();
    let labels = gp247_core::admin_shell::application::translator::translator()
        .await
        .expect("labels");
    let message = refused[1].message(&labels);
    assert!(message.contains("size") && !message.contains(":attribute"), "{message}");

    let mut ticked = submit(&[("site", "https://example.test"), ("legacy", "kept <b>as typed</b>")]);
    ticked.insert("size".into(), Submitted::Many(vec!["m".into(), "s".into()]));
    let checked = validate(CUSTOMERS, &ticked, None).await.expect("db").expect("valid");
    db::transaction(async |_| custom_fields::write("CUS-1", &checked).await)
        .await
        .expect("write");
    assert_eq!(value(&legacy, "CUS-1").await.as_deref(), Some("kept <b>as typed</b>"));

    db::query!("UPDATE gp247_admin_custom_field SET status = 0 WHERE id = {legacy}")
        .update()
        .await
        .expect("switch off");
    let again = validate(
        CUSTOMERS,
        &submit(&[("site", "https://example.test/new"), ("size", "")]),
        Some("CUS-1"),
    )
    .await
    .expect("db");
    assert!(again.is_err(), "the required checkbox is still checked");
    let mut again = submit(&[("site", "https://example.test/new")]);
    again.insert("size".into(), Submitted::Many(vec!["s".into()]));
    let checked = validate(CUSTOMERS, &again, Some("CUS-1"))
        .await
        .expect("db")
        .expect("valid");
    db::transaction(async |_| custom_fields::write("CUS-1", &checked).await)
        .await
        .expect("write");
    assert_eq!(value(&site, "CUS-1").await.as_deref(), Some("https://example.test/new"));
    assert_eq!(
        value(&legacy, "CUS-1").await.as_deref(),
        Some("kept <b>as typed</b>"),
        "switched off, kept"
    );
}

/// A password value never goes back to the form and a blank one keeps the stored value; copies and removals
/// cover every definition of the entity.
#[laravel::test(app = with_entities)]
async fn passwords_stay_on_the_server_and_values_follow_copies_and_removals(_app: Application) {
    assert_test_database().await;
    let secret = define(PRODUCTS, "secret", "password", "", false, true).await;
    let note = define(PRODUCTS, "note", "text", "", false, true).await;
    let checked = validate(PRODUCTS, &submit(&[("secret", "s3cret"), ("note", "n")]), None)
        .await
        .expect("db")
        .expect("valid");
    db::transaction(async |_| custom_fields::write("PRD-A", &checked).await)
        .await
        .expect("write");

    let labels = gp247_core::admin_shell::application::translator::translator()
        .await
        .expect("labels");
    let form = custom_fields::form(PRODUCTS, Some("PRD-A"), &labels)
        .await
        .expect("form");
    let shown = form.iter().find(|field| field.code == "secret").expect("secret field");
    assert_eq!(shown.value, "");
    assert_eq!(shown.password_set, Some(true));

    let blank = validate(PRODUCTS, &submit(&[("secret", ""), ("note", "n2")]), Some("PRD-A"))
        .await
        .expect("db")
        .expect("valid");
    db::query!("UPDATE gp247_admin_custom_field SET required = 1 WHERE id = {secret}")
        .update()
        .await
        .expect("now required");
    let never_filled = validate(PRODUCTS, &submit(&[("secret", ""), ("note", "n")]), Some("PRD-Z"))
        .await
        .expect("db")
        .expect_err("a record holding no password must fill a required one");
    assert_eq!(never_filled[0].rule, ValueRule::Required);
    db::transaction(async |_| custom_fields::write("PRD-A", &blank).await)
        .await
        .expect("write");
    assert_eq!(value(&secret, "PRD-A").await.as_deref(), Some("s3cret"));

    db::transaction(async |_| custom_fields::copy(PRODUCTS, "PRD-A", "PRD-B").await)
        .await
        .expect("copy");
    assert_eq!(value(&note, "PRD-B").await.as_deref(), Some("n2"));
    db::transaction(async |_| custom_fields::delete_for(PRODUCTS, &["PRD-A".to_string()]).await)
        .await
        .expect("delete");
    assert_eq!(value(&note, "PRD-A").await, None);
    assert_eq!(value(&note, "PRD-B").await.as_deref(), Some("n2"));
}

/// Definitions are shared by every store: only the root store writes them, and a definition records hold values
/// for keeps its entity and its kind.
#[laravel::test(app = with_entities)]
async fn definitions_in_use_keep_their_entity_and_kind_and_only_the_root_store_writes(_app: Application) {
    use gp247_core::admin_shell::application::custom_fields::DefinitionAuthor;
    use gp247_core::admin_shell::domain::custom_field::DefinitionInput;
    assert_test_database().await;
    let (root, other) = (DefinitionAuthor { root: true }, DefinitionAuthor { root: false });
    let secret = define(CUSTOMERS, "pin", "password", "", false, true).await;
    let input = |entity: &str, option: &str| DefinitionInput {
        entity: entity.into(),
        code: "pin".into(),
        name: "Pin".into(),
        option: option.into(),
        default: String::new(),
        required: false,
        status: true,
    };

    let refused = custom_fields::save(other, None, &input(PRODUCTS, "text"))
        .await
        .expect("save");
    assert_eq!(
        refused.expect_err("another store")[0].1,
        "admin.custom_field.rule_root_only"
    );
    assert_eq!(
        custom_fields::delete(other, std::slice::from_ref(&secret))
            .await
            .expect("delete"),
        0
    );
    assert_eq!(definitions(CUSTOMERS).await.len(), 1);

    custom_fields::save(root, Some(&secret), &input(CUSTOMERS, "text"))
        .await
        .expect("save")
        .expect("no value yet: the kind may change");
    custom_fields::save(root, Some(&secret), &input(CUSTOMERS, "password"))
        .await
        .expect("save")
        .expect("and back");
    let checked = validate(CUSTOMERS, &submit(&[("pin", "1234")]), None)
        .await
        .expect("db")
        .expect("valid");
    db::transaction(async |_| custom_fields::write("CUS-9", &checked).await)
        .await
        .expect("write");
    let fields: Vec<&str> = custom_fields::save(root, Some(&secret), &input(PRODUCTS, "text"))
        .await
        .expect("save")
        .expect_err("a stored password is never re-read as text nor moved to another entity")
        .iter()
        .map(|problem| problem.0)
        .collect();
    assert_eq!(fields, ["type", "option"]);

    db::transaction(async |_| custom_fields::copy(CUSTOMERS, "CUS-9", "CUS-10").await)
        .await
        .expect("copy");
    assert_eq!(
        value(&secret, "CUS-10").await,
        None,
        "a password value is not handed to a copy"
    );
}

/// The search box keeps the fields whose code or name contains the keyword; a keyword nothing contains leaves the list
/// empty.
#[laravel::test(app = with_entities)]
async fn the_field_list_finds_fields_by_code_or_name(app: Application) {
    assert_test_database().await;
    let admin = owner().await;
    define(PRODUCTS, "zq-size", "text", "", false, true).await;
    define(CUSTOMERS, "zq-width", "text", "", false, true).await;
    for (keyword, count) in [("size", 1), ("zq-", 2), ("nothing-like-it", 0)] {
        app.get(format!("{SCREEN}?q={keyword}"))
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("rows.total", count);
    }
}
