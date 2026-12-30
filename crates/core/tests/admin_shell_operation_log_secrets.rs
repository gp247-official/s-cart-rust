//! Feature-Test: the operation log never holds a password, a key or a token, nor the contents of a file, and a very
//! large form still leaves a row.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware

mod support;

use gp247_core::admin_shell::{admin_slots, mount_admin};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::extension_packages::Package;
use support::media::{png, upload};
use support::operations::{administrator, only_row, rows};

const CUSTOM: &str = "/gp247_admin/config/custom";
const PRIVATE: &str = "Very-Private-77";

/// A crate whose address carries a token.
struct InvitationProvider;

impl ServiceProvider for InvitationProvider {
    /// Declares the paths of the crate.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config).routes(["invitation/*"]);
    }

    /// Mounts the address.
    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |_| {},
            |route| {
                route.post("/invitation/{token}/accept", async |request: Request| {
                    #[laravel::input]
                    struct Anything {
                        note: Option<String>,
                    }
                    request.parse::<Anything>().map(|form| form.note.unwrap_or_default())
                });
            },
        );
    }
}

/// Test application with the invitation crate, masking the fields named like `pin` too.
fn with_invitations() -> Application {
    support::configure()
        .with_env("GP247_ADMIN_LOG_EXCEPT", "pin")
        .with_providers(|providers| {
            providers.add(InvitationProvider);
        })
        .create()
}

/// The passwords of the password form do not reach the table.
#[laravel::test(app = support::create)]
async fn a_changed_password_is_not_in_the_log(app: Application) {
    let admin = administrator("owner").await;
    app.post("/gp247_admin/auth/change-password")
        .acting_as(&admin)
        .json(json!({
            "current_password": "Correct-Horse-9", "password": PRIVATE, "password_confirmation": PRIVATE,
        }))
        .await
        .assert_redirect();
    let row = only_row().await;
    assert!(
        !row.input.contains(PRIVATE) && !row.input.contains("Correct-Horse-9"),
        "{}",
        row.input
    );
    assert_eq!(row.content()["data"]["password"], "***");
}

/// The mail password of the settings is masked, the other settings are readable.
#[laravel::test(app = support::create)]
async fn a_secret_setting_is_masked_beside_the_readable_ones(app: Application) {
    let admin = administrator("owner").await;
    app.post("/gp247_admin/config/email")
        .acting_as(&admin)
        .json(json!({
            "values": { "smtp_host": "mail.example.test", "smtp_password": PRIVATE },
            "current_password": "Correct-Horse-9",
        }))
        .await;
    let row = only_row().await;
    assert!(!row.input.contains(PRIVATE), "{}", row.input);
    assert_eq!(row.content()["data"]["current_password"], "***");
    let values = &row.content()["data"]["values"];
    assert_eq!(
        (&values["smtp_host"], &values["smtp_password"]),
        (&json!("mail.example.test"), &json!("***"))
    );
}

/// The value of a free setting may be anything, so it is never readable.
#[laravel::test(app = support::create)]
async fn the_value_of_a_free_setting_is_masked(app: Application) {
    let admin = administrator("owner").await;
    app.post(CUSTOM)
        .acting_as(&admin)
        .json(json!({ "key": "gateway_code", "value": PRIVATE }))
        .await
        .assert_redirect();
    let id = db::query!("SELECT id FROM gp247_admin_config WHERE key = 'gateway_code'")
        .scalar::<i32>()
        .await
        .unwrap()
        .unwrap();
    app.post(format!("{CUSTOM}/{id}"))
        .acting_as(&admin)
        .json(json!({ "value": PRIVATE, "detail": "Payment" }))
        .await
        .assert_redirect();
    let rows = rows().await;
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert!(!row.input.contains(PRIVATE), "{}", row.input);
        assert_eq!(row.content()["data"]["value"], "***");
    }
    assert_eq!(rows[1].content()["data"]["detail"], "Payment");
}

/// A secret an installed plugin declares is masked whatever its name, from the first save on.
#[laravel::test(app = support::extension_packages::create_with_secret_key)]
async fn a_secret_setting_of_an_installed_plugin_is_masked_whatever_its_name(app: Application) {
    let admin = administrator("owner").await;
    Package::plugin("Banner", "1.0")
        .manifest(|manifest| manifest["admin"]["config"]["sections"][0]["fields"][1]["key"] = json!("door"))
        .install()
        .await;
    app.post("/gp247_admin/ext/Banner/config")
        .acting_as(&admin)
        .json(json!({ "values": { "Banner_text": "Summer sale", "Banner_door": PRIVATE } }))
        .await
        .assert_redirect();
    let row = only_row().await;
    assert!(!row.input.contains(PRIVATE), "{}", row.input);
    assert_eq!(
        row.content()["data"]["values"],
        json!({ "Banner_text": "Summer sale", "Banner_door": "***" })
    );
}

/// A setting stored encrypted and a custom field holding a password are masked by what they are, not by their names.
#[laravel::test(app = with_invitations)]
async fn encrypted_settings_and_password_fields_are_masked_whatever_their_names(app: Application) {
    let admin = administrator("owner").await;
    db::query!(
        r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort)
           VALUES ('', 'door', 'door_code', 'x', 1, '1', 0)"#
    )
    .insert()
    .await
    .unwrap();
    db::query!(
        r#"INSERT INTO gp247_admin_custom_field (id, type, code, name, required, status, option)
           VALUES ('CF-1', 'gp247_shop_customer', 'gate', 'Gate', 0, 1, 'password')"#
    )
    .insert()
    .await
    .unwrap();
    app.post("/gp247_admin/invitation/a/accept")
        .acting_as(&admin)
        .json(json!({
            "values": { "door_code": PRIVATE, "color": "red" },
            "custom_fields": { "gate": PRIVATE, "size": "L" },
        }))
        .await
        .assert_ok();
    let row = only_row().await;
    assert!(!row.input.contains(PRIVATE), "{}", row.input);
    let data = &row.content()["data"];
    assert_eq!(
        (&data["values"]["color"], &data["custom_fields"]["size"]),
        (&json!("red"), &json!("L"))
    );
}

/// A token in the address and a field the owner asked to mask are masked.
#[laravel::test(app = with_invitations)]
async fn a_token_in_the_address_and_the_fields_the_owner_named_are_masked(app: Application) {
    let admin = administrator("owner").await;
    app.post(format!("/gp247_admin/invitation/{PRIVATE}/accept"))
        .acting_as(&admin)
        .json(json!({ "card_pin": PRIVATE, "note": "ok" }))
        .await
        .assert_ok();
    let row = only_row().await;
    assert_eq!(row.path, "/gp247_admin/invitation/***/accept");
    assert_eq!(row.content()["data"], json!({ "card_pin": "***", "note": "ok" }));
}

/// An uploaded file leaves its name and size, not its contents.
#[laravel::test(app = support::create)]
async fn an_uploaded_file_leaves_its_name_and_size_only(app: Application) {
    let admin = administrator("owner").await;
    let _disk = storage::fake("media").expect("fake media disk");
    upload(&app, &admin, &[("category", "content")], "Summer sale.png", png())
        .await
        .assert_status(201);
    let content = only_row().await.content();
    assert_eq!(content["data"]["category"], "content");
    assert_eq!(
        content["data"]["_upload"],
        json!([{ "name": "Summer sale.png", "size": png().len() }])
    );
}

/// Somebody who may not upload cannot make the server take the file in, and the attempt is recorded once.
#[laravel::test(app = support::create)]
async fn a_refused_upload_leaves_one_row_without_the_file(app: Application) {
    administrator("owner").await;
    let clerk = support::staff("clerk").await;
    let _disk = storage::fake("media").expect("fake media disk");
    upload(&app, &clerk, &[("category", "content")], "a.png", png())
        .await
        .assert_forbidden();
    let row = only_row().await;
    assert_eq!((row.result().as_str(), &row.content()["data"]), ("denied", &json!({})));
}

/// A form too large for a row loses the end of its long texts.
#[laravel::test(app = support::create)]
async fn a_very_large_form_still_leaves_a_row(app: Application) {
    let admin = administrator("owner").await;
    app.post(CUSTOM)
        .acting_as(&admin)
        .json(json!({ "key": "long_text", "value": "x", "note": "x".repeat(64_000) }))
        .await
        .assert_redirect();
    let content: Value = only_row().await.content();
    assert_eq!(
        (&content["result"], &content["data"]["key"]),
        (&json!("done"), &json!("long_text"))
    );
    assert!(content.to_string().len() < 2_000);
}
