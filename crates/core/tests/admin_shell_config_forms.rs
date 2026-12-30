//! Feature-Test: the site owner opens the configuration hub, edits General settings and Email & SMTP of the
//! store they work on, and another crate adds its own tab and form to the hub; secrets never reach the browser.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-005
// @aidlc-story US-UI-008
// @aidlc-story US-AUI-config-form-sections
// @aidlc-story US-AUI-config-form-secret-write-only
// @aidlc-story US-AUI-smtp-secret-queue-guard
// @aidlc-story US-admin-shell-locked-config-effective-state
// @aidlc-story US-admin-shell-config-value-verbatim
// @aidlc-story US-AUI-core-config-store-scope
// @aidlc-story US-AUI-config-form-store-scope
// @aidlc-story US-admin-shell-config-hub-tab-registry
// @aidlc-adr ADR-admin-shell-list-form-protocol

mod support;

use std::sync::LazyLock;

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::admin_slots;
use gp247_core::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigLock, ConfigSection};
use gp247_core::admin_shell::domain::registry::ConfigTab;
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::config::{Config, Env};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::model::create;
use laravel::testing::prelude::*;

const HUB: &str = "/gp247_admin/config";
const GENERAL: &str = "/gp247_admin/config/general";
const EMAIL: &str = "/gp247_admin/config/email";
/// Password of [`administrator`], asked again by the mail settings.
const OWN_PASSWORD: (&str, &str) = ("current_password", "Correct-Horse-9");
static SECRET_KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));

/// A crate other than the core: a "shipping" tab whose form has a key fixed by the server's configuration.
struct ShippingProvider;

impl ServiceProvider for ShippingProvider {
    /// Declares the tab and its form.
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config)
            .config_tab(ConfigTab::new("shipping", "admin.shipping", "config/shipping").order(40))
            .config_form(
                ConfigFormSpec::new("shipping", "admin.shipping", "shipping_config")
                    .section(
                        ConfigSection::new("rates", "admin.shipping")
                            .field(ConfigField::text("shipping_origin", "admin.shipping.origin"))
                            .field(ConfigField::text("shipping_carrier", "admin.shipping.carrier")),
                    )
                    .lock(
                        "shipping_carrier",
                        ConfigLock {
                            value: Some("acme-freight".into()),
                            reason: "admin.locked".into(),
                            url: None,
                        },
                    ),
            );
    }
}

/// Test application with a secret key, so SMTP passwords can be stored.
fn with_secret_key() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", SECRET_KEY.as_str())
        .create()
}

/// Test application with the shipping crate installed.
fn with_shipping() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ShippingProvider);
        })
        .create()
}

/// Creates an administrator (rolled back with the test), with the default translations in place.
async fn administrator() -> AdminUser {
    support::seed_translations().await;
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    support::grant_role(&admin, "administrator").await;
    admin
}

/// A stored setting row.
#[derive(Debug, PartialEq, Eq, db::FromRow)]
struct Setting {
    value: Option<String>,
    store_id: String,
    code: String,
    security: Option<i32>,
}

/// Stored `(value, store_id, code, security)` of a setting, if any.
async fn stored(key: &str) -> Option<(Option<String>, String, String, i32)> {
    db::query!("SELECT value, store_id, code, security FROM gp247_admin_config WHERE key = {key}")
        .select_one_as::<Setting>()
        .await
        .expect("select setting")
        .map(|row| (row.value, row.store_id, row.code, row.security.unwrap_or_default()))
}

/// The hub opens the first configuration tab, General settings.
#[laravel::test(app = support::create)]
async fn the_hub_opens_the_first_tab_the_administrator_may_open(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get(HUB).acting_as(&admin).await.assert_redirect_to(GENERAL);
}

/// General settings show their blocks in order with the tabs of the hub; a saved name is stored for the root
/// store without the spaces typed around it, and shown on the next visit.
#[laravel::test(app = support::create)]
async fn general_settings_are_saved_for_the_root_store(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    let page = app.get(GENERAL).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::config/Form", env!("CARGO_MANIFEST_DIR"));
    page.equals("form.key", "general")
        .equals("form.sections.0.id", "identity")
        .equals("form.sections.0.title", "Site identity")
        .equals("form.sections.0.fields.0.key", "ADMIN_NAME")
        .equals("form.sections.0.fields.0.label", "Admin name")
        .equals("form.sections.1.fields.0.kind", "bool")
        .equals("form.sections.1.fields.0.value", "0")
        .equals("tabs.0.key", "general")
        .equals("tabs.1.key", "email")
        .equals("tabs.2.key", "custom")
        .equals("active", "general");

    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .form([
            ("values[ADMIN_NAME]", "  Corner <Shop> "),
            ("values[hidden_copyright_footer]", "1"),
        ])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .flash("status", "Setting saved.")
        .equals("form.sections.0.fields.0.value", "Corner <Shop>")
        .equals("form.sections.1.fields.0.value", "1");
    let (value, store, code, _) = stored("ADMIN_NAME").await.expect("ADMIN_NAME stored");
    assert_eq!(
        (value.as_deref(), store.as_str(), code.as_str()),
        (Some("Corner <Shop>"), "1", "admin_config")
    );
}

/// A setting the administrator empties is saved empty, not refused as missing (a blank field arrives as null).
#[laravel::test(app = support::create)]
async fn an_emptied_text_setting_is_saved_empty_instead_of_being_refused(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .form([("values[ADMIN_NAME]", "Corner Shop")])
        .await
        .assert_redirect_to(GENERAL);
    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .form([("values[ADMIN_NAME]", "")])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .flash("status", "Setting saved.")
        .equals("form.sections.0.fields.0.value", "");
}

/// A value longer than any setting may hold is refused before the form is read, now that fields may be empty.
#[laravel::test(app = support::create)]
async fn an_oversized_value_is_still_refused(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let huge = "x".repeat(65_536);
    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .form([("values[NOT_A_SETTING]", huge.as_str())])
        .await
        .assert_redirect_back_with_errors(&["values.NOT_A_SETTING"]);
}

/// The SMTP password is encrypted, never sent back to the page (only whether it is set), kept when the field
/// is left blank and emptied only on request; SMTP texts are stored exactly as typed and the SMTP switch lives
/// in the GLOBAL row shared by every store.
#[laravel::test(app = with_secret_key)]
async fn the_smtp_password_is_write_only_and_smtp_values_skip_text_normalisation(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let password = "p&ss \"word\" ";

    let page = app.get(EMAIL).acting_as(&admin).await.assert_ok().assert_inertia();
    page.equals("form.sections.0.fields.1.key", "smtp_mode")
        .equals("form.sections.0.fields.1.global", true)
        .equals("form.sections.1.fields.4.key", "smtp_password")
        .equals("form.sections.1.fields.4.secretSet", false);

    app.post(EMAIL)
        .from(EMAIL)
        .acting_as(&admin)
        .form([
            OWN_PASSWORD,
            ("values[smtp_mode]", "1"),
            ("values[smtp_user]", " mailer@example.test "),
            ("values[smtp_password]", password),
            ("values[smtp_port]", "587"),
            ("values[smtp_security]", "tls"),
        ])
        .await
        .assert_redirect_to(EMAIL);
    let (sealed, store, code, security) = stored("smtp_password").await.expect("password stored");
    assert_eq!((store.as_str(), code.as_str(), security), ("1", "smtp_config", 1));
    assert_ne!(
        sealed.as_deref(),
        Some(password),
        "the password must be stored encrypted"
    );
    // WHY: the global TrimStrings middleware trims every input before it reaches the form (as Laravel PHP does);
    // "verbatim" only means the stored-text normalisation is not applied on top.
    assert_eq!(
        stored("smtp_user").await.unwrap().0.as_deref(),
        Some("mailer@example.test")
    );
    let (mode, mode_store, mode_code, _) = stored("smtp_mode").await.expect("smtp_mode stored");
    assert_eq!(
        (mode.as_deref(), mode_store.as_str(), mode_code.as_str()),
        (Some("1"), "0", "env_mail")
    );

    let response = app.get(EMAIL).acting_as(&admin).await;
    let body = response.assert_ok().text();
    assert!(
        !body.contains("p&amp;ss") && !body.contains("p&ss"),
        "the password reached the page"
    );
    response
        .assert_inertia()
        .equals("form.sections.1.fields.4.secretSet", true)
        .equals("form.sections.1.fields.4.value", serde_json::Value::Null);

    app.post(EMAIL)
        .from(EMAIL)
        .acting_as(&admin)
        .form([
            OWN_PASSWORD,
            ("values[smtp_password]", ""),
            ("values[smtp_name]", "The shop"),
        ])
        .await
        .assert_redirect_to(EMAIL);
    assert_eq!(
        stored("smtp_password").await.unwrap().0,
        sealed,
        "a blank field keeps the password"
    );

    app.post(EMAIL)
        .from(EMAIL)
        .acting_as(&admin)
        .form([OWN_PASSWORD, ("clear[]", "smtp_password")])
        .await
        .assert_redirect_to(EMAIL);
    assert_eq!(stored("smtp_password").await.unwrap().0.as_deref(), Some(""));
}

/// Wrong values are reported next to their fields and nothing of the form is stored.
#[laravel::test(app = with_secret_key)]
async fn wrong_values_are_refused_and_nothing_is_stored(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.post(EMAIL)
        .from(EMAIL)
        .acting_as(&admin)
        .form([
            OWN_PASSWORD,
            ("values[smtp_host]", "smtp.example.test"),
            ("values[smtp_port]", "70000"),
            ("values[smtp_security]", "starttls"),
            ("values[smtp_from]", "not an address"),
            ("values[smtp_name]", "Shop\r\nBcc: someone@example.test"),
        ])
        .await
        .assert_redirect_back_with_errors(&[
            "values.smtp_port",
            "values.smtp_security",
            "values.smtp_from",
            "values.smtp_name",
        ]);
    assert_eq!(stored("smtp_host").await, None);
}

/// Without a secret key on the server the password is refused, instead of being stored readable, and the typed
/// password is not kept in the session as old input.
#[laravel::test(app = support::create)]
async fn a_password_is_refused_when_the_server_has_no_secret_key(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.post(EMAIL)
        .from(EMAIL)
        .acting_as(&admin)
        .form([
            OWN_PASSWORD,
            ("values[smtp_password]", "secret"),
            ("values[smtp_host]", "smtp.example.test"),
        ])
        .await
        .assert_redirect_back_with_errors(&["values.smtp_password"])
        .assert_session_missing_input("values.smtp_password")
        .assert_session_missing_input("values.smtp_host");
    assert_eq!(stored("smtp_password").await, None);
    assert_eq!(stored("smtp_host").await, None);
}

/// A form no crate registered does not exist.
#[laravel::test(app = support::create)]
async fn an_unknown_configuration_form_finds_nothing(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;

    app.get("/gp247_admin/config/robots")
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post("/gp247_admin/config/robots")
        .acting_as(&admin)
        .form([("values[x]", "1")])
        .await
        .assert_not_found();
}

/// Another crate's tab joins the hub after the core's, and its form shows a locked key with the value in force
/// and the reason, never writing it.
#[laravel::test(app = with_shipping)]
async fn another_crate_adds_a_tab_whose_locked_key_shows_the_value_in_force(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let shipping = "/gp247_admin/config/shipping";

    app.get(shipping)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("tabs.3.key", "shipping")
        .equals("tabs.3.url", shipping)
        .equals("form.sections.0.fields.1.value", "acme-freight")
        .equals("form.sections.0.fields.1.locked.reason", "locked");

    app.post(shipping)
        .from(shipping)
        .acting_as(&admin)
        .form([
            ("values[shipping_origin]", "Hanoi"),
            ("values[shipping_carrier]", "other"),
        ])
        .await
        .assert_redirect_to(shipping);
    assert_eq!(stored("shipping_origin").await.unwrap().0.as_deref(), Some("Hanoi"));
    assert_eq!(stored("shipping_carrier").await, None, "a locked key is never written");
}

/// The mail server decides who reads password reset links, so somebody holding every configuration permission but not the
/// administrator role neither sees nor changes it, and is not offered the tab.
#[laravel::test(app = with_secret_key)]
async fn only_administrators_open_the_mail_settings(app: Application) {
    assert_test_database().await;
    let staff = support::staff("editor").await;
    support::grant_permission(&staff, "all_configuration", "ANY::gp247_admin/config/*").await;

    let general = app.get(GENERAL).acting_as(&staff).await;
    general.assert_ok().assert_dont_see("config/email");
    app.get(EMAIL).acting_as(&staff).await.assert_forbidden();
    app.post(EMAIL)
        .acting_as(&staff)
        .form([OWN_PASSWORD, ("values[smtp_host]", "smtp.attacker.test")])
        .await
        .assert_forbidden();
    app.post(format!("{EMAIL}/test"))
        .acting_as(&staff)
        .form([("to", "someone@example.test")])
        .await
        .assert_forbidden();
    assert_eq!(stored("smtp_host").await, None);
}

/// A saved SMTP password goes only to the server it was typed for: another server, port, encryption or account asks for it
/// again; what does not decide where it goes is saved without it.
#[laravel::test(app = with_secret_key)]
async fn another_mail_server_asks_for_the_password_again(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    // WHY: the form allows six saves a minute.
    let save = async |fields: &[(&str, &str)]| {
        laravel::cache::flush().await.expect("reset the limit");
        let fields: Vec<_> = fields.iter().copied().chain([OWN_PASSWORD]).collect();
        app.post(EMAIL).from(EMAIL).acting_as(&admin).form(fields).await
    };
    save(&[
        ("values[smtp_host]", "smtp.example.test"),
        ("values[smtp_port]", "587"),
        ("values[smtp_user]", "mailer"),
        ("values[smtp_password]", "first-secret"),
    ])
    .await
    .assert_redirect_to(EMAIL);
    let sealed = stored("smtp_password").await.expect("password").0;

    for (field, value) in [
        ("values[smtp_host]", "smtp.elsewhere.test"),
        ("values[smtp_port]", "2525"),
        ("values[smtp_security]", "ssl"),
        ("values[smtp_user]", "somebody"),
    ] {
        save(&[(field, value), ("values[smtp_password]", "")])
            .await
            .assert_invalid(&["values.smtp_password"]);
    }
    assert_eq!(
        stored("smtp_host").await.unwrap().0.as_deref(),
        Some("smtp.example.test")
    );

    save(&[
        ("values[smtp_host]", "smtp.example.test"),
        ("values[smtp_name]", "The shop"),
        ("values[smtp_password]", ""),
    ])
    .await
    .assert_redirect_to(EMAIL);
    assert_eq!(stored("smtp_password").await.unwrap().0, sealed);

    save(&[
        ("values[smtp_host]", "smtp.elsewhere.test"),
        ("values[smtp_password]", "second-secret"),
    ])
    .await
    .assert_redirect_to(EMAIL);
    save(&[("values[smtp_host]", "smtp.third.test"), ("clear[]", "smtp_password")])
        .await
        .assert_redirect_to(EMAIL);
    assert_eq!(stored("smtp_host").await.unwrap().0.as_deref(), Some("smtp.third.test"));
}

/// Whoever chooses the mail server reads the password reset links of everybody, so saving the mail settings takes the
/// administrator's own password again; an open session alone changes nothing, whatever way the address of the form is
/// written. The other forms do not ask.
#[laravel::test(app = with_secret_key)]
async fn the_mail_settings_are_saved_only_with_the_administrators_own_password(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let save = |url: &str, password: Option<&str>| {
        let mut form = vec![("values[smtp_host]", "smtp.elsewhere.test")];
        form.extend(password.map(|password| ("current_password", password)));
        app.post(url).from(EMAIL).acting_as(&admin).form(form)
    };

    save(EMAIL, None)
        .await
        .assert_redirect_back_with_errors(&["current_password"]);
    save(EMAIL, Some("Not-the-password-1"))
        .await
        .assert_redirect_back_with_errors(&["current_password"]);
    save("/gp247_admin/config/%65mail", None).await.assert_status(403);
    assert_eq!(stored("smtp_host").await, None, "saved without the password");

    app.post(GENERAL)
        .from(GENERAL)
        .acting_as(&admin)
        .form([("values[ADMIN_NAME]", "My shop")])
        .await
        .assert_redirect_to(GENERAL)
        .assert_valid(&["current_password"]);

    save(EMAIL, Some("Correct-Horse-9")).await.assert_redirect_to(EMAIL);
    assert_eq!(
        stored("smtp_host").await.unwrap().0.as_deref(),
        Some("smtp.elsewhere.test")
    );

    for _ in 0..3 {
        save(EMAIL, Some("Not-the-password-1"))
            .await
            .assert_redirect_back_with_errors(&["current_password"]);
    }
    save(EMAIL, Some("Correct-Horse-9"))
        .await
        .assert_redirect_back_with_errors(&["current_password"])
        .assert_invalid_messages(&[("current_password", "Too many tries")]);
}
