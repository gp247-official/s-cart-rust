//! The core's own configuration screens (US-UI-005, US-AUI-core-config-store-scope): the hub tabs General,
//! Email & SMTP and Custom config, and the specs of the two forms, keyed and coded as in S-Cart PHP.
//! Password policy stays a screen of its own under System › Security (one block per audience does not fit
//! the field list of a form).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-005
// @aidlc-story US-AUI-core-config-store-scope
// @aidlc-story US-admin-shell-config-hub-tab-registry
// @aidlc-story US-admin-shell-config-value-verbatim

use laravel::config::Config;
use laravel::db;

use super::mail_check::state_for;
use super::readiness::form_readiness;
use super::translator::translator;
use crate::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigSection, FieldKind, SelectOption};
use crate::admin_shell::domain::readiness::{ReadinessItem, ReadinessState};
use crate::admin_shell::domain::registry::ConfigTab;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::kernel::StoreId;

/// Admin path of the hub.
pub const HUB_PATH: &str = "config";
/// Key of the General form and tab.
pub const GENERAL: &str = "general";
/// Key of the Email & SMTP form and tab.
pub const EMAIL: &str = "email";
/// Key of the Custom config tab.
pub const CUSTOM: &str = "custom";
/// Highest SMTP port.
const MAX_PORT: i64 = 65_535;

/// The core's hub tabs, in S-Cart PHP order.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-hub-tab-registry
pub fn core_tabs() -> [ConfigTab; 3] {
    [
        ConfigTab::new(GENERAL, "admin.cfg_general", format!("{HUB_PATH}/{GENERAL}")).order(10),
        ConfigTab::new(EMAIL, "admin.cfg_email", format!("{HUB_PATH}/{EMAIL}")).order(20),
        ConfigTab::new(CUSTOM, "admin.cfg_custom", format!("{HUB_PATH}/{CUSTOM}")).order(30),
    ]
}

/// General settings: the admin's name and title, and the two copyright switches (code `admin_config`).
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub fn general_form() -> ConfigFormSpec {
    ConfigFormSpec::new(GENERAL, "admin.cfg_general", "admin_config")
        .section(
            ConfigSection::new("identity", "admin.config.section_identity")
                .field(ConfigField::text("ADMIN_NAME", "admin.env.ADMIN_NAME"))
                .field(ConfigField::text("ADMIN_TITLE", "admin.env.ADMIN_TITLE")),
        )
        .section(
            ConfigSection::new("copyright", "admin.config.section_copyright")
                .field(ConfigField::bool(
                    "hidden_copyright_footer",
                    "admin.env.hidden_copyright_footer",
                ))
                .field(ConfigField::bool(
                    "hidden_copyright_footer_admin",
                    "admin.env.hidden_copyright_footer_admin",
                )),
        )
}

/// Email & SMTP: the store's mail switch (code `email_action`), the SMTP switch shared by every store
/// (GLOBAL `smtp_mode`, code `env_mail`) and the store's SMTP account (code `smtp_config`), stored exactly as
/// typed with the password encrypted. The mail queue switch of S-Cart PHP is not offered: a VPS always runs
/// the queue worker.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-value-verbatim
pub fn email_form() -> ConfigFormSpec {
    let smtp_text = |key: &str, label: &str| ConfigField::text(key, label).verbatim();
    ConfigFormSpec::new(EMAIL, "admin.cfg_email", "email_action")
        .section(
            ConfigSection::new("mode", "admin.email.config_mode")
                .field(ConfigField::bool(
                    "email_action_mode",
                    "email.email_action.email_action_mode",
                ))
                .field(
                    ConfigField::bool("smtp_mode", "admin.use_smtp")
                        .hint("admin.smtp_mode_help")
                        .global()
                        .code("env_mail"),
                ),
        )
        .section(
            ConfigSection::new("smtp", "admin.smtp_config")
                .code("smtp_config")
                .field(smtp_text("smtp_host", "email.config_smtp.smtp_host").outbound_host())
                .field(
                    ConfigField::new(
                        "smtp_port",
                        "email.config_smtp.smtp_port",
                        FieldKind::Number { min: 1, max: MAX_PORT },
                    )
                    .verbatim(),
                )
                .field(
                    ConfigField::new(
                        "smtp_security",
                        "email.config_smtp.smtp_security",
                        FieldKind::Select(vec![
                            SelectOption::new("", "email.config_smtp.smtp_security_auto"),
                            SelectOption::new("tls", "email.config_smtp.smtp_security_tls"),
                            SelectOption::new("ssl", "email.config_smtp.smtp_security_ssl"),
                        ]),
                    )
                    .verbatim(),
                )
                .field(smtp_text("smtp_user", "email.config_smtp.smtp_user"))
                .field(
                    ConfigField::new("smtp_password", "email.config_smtp.smtp_password", FieldKind::Secret).sent_to([
                        "smtp_host",
                        "smtp_port",
                        "smtp_security",
                        "smtp_user",
                    ]),
                )
                .field(smtp_text("smtp_name", "email.config_smtp.smtp_name"))
                .field(ConfigField::new("smtp_from", "email.config_smtp.smtp_from", FieldKind::Email).verbatim()),
        )
}

/// Both forms of the core.
pub fn core_forms() -> [ConfigFormSpec; 2] {
    [general_form(), email_form()]
}

/// Conditions of the Email & SMTP form: whether the store sends messages at all, and has an address to receive its own.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-form-readiness
pub fn declare_readiness(config: &mut Config) {
    form_readiness(config, EMAIL, |store| Box::pin(mail_conditions(store)));
}

/// What [`declare_readiness`] finds for `store`.
async fn mail_conditions(store: StoreId) -> laravel::Result<Vec<ReadinessItem>> {
    let labels = translator().await?;
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    let id = store.as_str();
    let email: Option<String> = db::query!("SELECT COALESCE(email, '') FROM gp247_admin_store WHERE id = {id}")
        .scalar::<String>()
        .await?;
    let item = |key: &str, met: bool, fix: Option<(&str, &str)>| {
        let fix = fix.filter(|_| !met);
        let text = if met {
            format!("admin.contact.readiness_{key}_ok")
        } else {
            format!("admin.contact.readiness_{key}")
        };
        ReadinessItem {
            key: key.to_owned(),
            state: if met {
                ReadinessState::Ok
            } else {
                ReadinessState::Warning
            },
            message: labels.get(&text, &[]),
            fix_url: fix.map(|(path, _)| format!("{prefix}/{path}")),
            fix_label: fix.map(|(_, label)| labels.get(label, &[])),
        }
    };
    Ok(vec![
        // WHY no link: the switch is on this very form.
        item("system_mail", state_for(&store).await?.mail_on, None),
        item(
            "store_email",
            email.is_some_and(|email| !email.trim().is_empty()),
            Some(("store_info", "admin.contact.readiness_fix_store")),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin_shell::domain::config_form::FieldScope;

    #[test]
    fn the_core_forms_are_well_formed() {
        for form in core_forms() {
            assert!(form.problems().is_empty(), "{}: {:?}", form.key, form.problems());
        }
    }

    #[test]
    fn only_smtp_mode_is_global_and_smtp_rows_keep_their_php_code() {
        let email = email_form();
        let global: Vec<_> = email
            .fields()
            .filter(|f| f.scope == FieldScope::Global)
            .map(|f| f.key.as_str())
            .collect();
        assert_eq!(global, ["smtp_mode"]);
        assert_eq!(email.code_of("smtp_password"), "smtp_config");
        assert_eq!(email.code_of("email_action_mode"), "email_action");
        assert_eq!(email.code_of("smtp_mode"), "env_mail");
        assert!(
            email
                .fields()
                .filter(|f| f.key.starts_with("smtp_") && f.key != "smtp_mode")
                .all(|f| f.verbatim || f.is_secret())
        );
    }

    #[test]
    fn tabs_point_below_the_hub() {
        let paths: Vec<_> = core_tabs().iter().map(|t| t.path.clone()).collect();
        assert_eq!(paths, ["config/general", "config/email", "config/custom"]);
    }
}
