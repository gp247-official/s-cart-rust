//! Feature-Test: a configuration form shows what the feature behind it still needs, for the store being edited and as it
//! is now; when that cannot be told, the form still works.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-config-form-readiness
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

mod support;

use gp247_core::admin_shell::application::readiness::form_readiness;
use gp247_core::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigSection, FieldKind};
use gp247_core::admin_shell::domain::readiness::{ReadinessItem, ReadinessState};
use gp247_core::admin_shell::{AdminUser, admin_slots};
use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use laravel::config::{Config, Env};
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mail::save_setting;
use support::operations::administrator;

/// A condition named `key`.
fn item(key: &str, state: ReadinessState) -> ReadinessItem {
    ReadinessItem {
        key: key.into(),
        state,
        message: format!("condition {key}"),
        fix_url: None,
        fix_label: None,
    }
}

/// A crate with a form needing an address, and one whose conditions cannot be read.
struct KilnProvider;

impl ServiceProvider for KilnProvider {
    /// Registers both forms and their conditions.
    fn config(&self, config: &mut Config, _env: &Env) {
        for form in ["kiln", "furnace"] {
            let key = format!("{form}_address");
            admin_slots(config).config_form(ConfigFormSpec::new(form, "Kiln", "kiln_config").section(
                ConfigSection::new("main", "Main").field(ConfigField::new(
                    key,
                    "Address",
                    FieldKind::Text { max: 100 },
                )),
            ));
        }
        form_readiness(config, "kiln", |store| {
            Box::pin(async move {
                let values = laravel::resolve::<CoreConfigRepository>().await?.values(&store).await?;
                let address = values.get("kiln_address").is_some_and(|address| !address.is_empty());
                let state = if address {
                    ReadinessState::Ok
                } else {
                    ReadinessState::Error
                };
                Ok(vec![item("power", ReadinessState::Ok), item("address", state)])
            })
        });
        form_readiness(config, "furnace", |_| {
            Box::pin(async { Err(laravel::Error::msg("secret-of-the-furnace")) })
        });
    }
}

/// Test application with the kiln crate.
fn with_kiln() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(KilnProvider);
        })
        .create()
}

/// Keys and outcomes of the conditions of form `form`.
async fn conditions(app: &Application, admin: &AdminUser, form: &str) -> Vec<(String, String)> {
    let page = app
        .get(format!("/gp247_admin/config/{form}"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.prop("readiness")
        .and_then(Value::as_array)
        .expect("readiness")
        .iter()
        .map(|item| {
            (
                item["key"].as_str().unwrap().into(),
                item["state"].as_str().unwrap().into(),
            )
        })
        .collect()
}

/// `(key, state)` as owned texts.
fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(key, state)| ((*key).into(), (*state).into()))
        .collect()
}

/// What is missing comes first, and is gone right after it was saved.
#[laravel::test(app = with_kiln)]
async fn a_form_shows_what_is_missing_until_it_is_saved(app: Application) {
    let admin = administrator("owner").await;
    assert_eq!(
        conditions(&app, &admin, "kiln").await,
        pairs(&[("address", "error"), ("power", "ok")])
    );
    app.post("/gp247_admin/config/kiln")
        .acting_as(&admin)
        .json(json!({ "values": { "kiln_address": "Harbour 7" } }))
        .await
        .assert_redirect();
    assert_eq!(
        conditions(&app, &admin, "kiln").await,
        pairs(&[("power", "ok"), ("address", "ok")])
    );
}

/// When the conditions cannot be read, the form says so, keeps the reason to the log and still saves.
#[laravel::test(app = with_kiln)]
async fn a_form_whose_conditions_cannot_be_read_still_works(app: Application) {
    let admin = administrator("owner").await;
    assert_eq!(
        conditions(&app, &admin, "furnace").await,
        pairs(&[("unchecked", "warning")])
    );
    let page = app.get("/gp247_admin/config/furnace").acting_as(&admin).await;
    assert!(!page.text().contains("secret-of-the-furnace"));
    app.post("/gp247_admin/config/furnace")
        .acting_as(&admin)
        .json(json!({ "values": { "furnace_address": "Harbour 8" } }))
        .await
        .assert_redirect();
}

/// The mail form names what keeps messages from going out and where the address of the store is typed.
#[laravel::test(app = with_kiln)]
async fn the_mail_form_tells_a_store_without_mail_or_address(app: Application) {
    let admin = administrator("owner").await;
    support::insert_store("1", "root", "localhost").await;
    let set = async |email: &str, switch: &str| {
        db::query!("UPDATE gp247_admin_store SET email = {email} WHERE id = '1'")
            .update()
            .await
            .unwrap();
        save_setting("1", "email_action", "email_action_mode", switch, false).await;
        conditions(&app, &admin, "email").await
    };
    assert_eq!(
        set("", "0").await,
        pairs(&[("system_mail", "warning"), ("store_email", "warning")])
    );
    app.get("/gp247_admin/config/email")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("readiness.0.fix_url", Value::Null)
        .equals("readiness.1.fix_url", "/gp247_admin/store_info")
        .equals("readiness.1.fix_label", "Store information");
    assert_eq!(
        set("shop@example.test", "0").await,
        pairs(&[("system_mail", "warning"), ("store_email", "ok")])
    );
    assert_eq!(
        set("shop@example.test", "1").await,
        pairs(&[("system_mail", "ok"), ("store_email", "ok")])
    );
}
