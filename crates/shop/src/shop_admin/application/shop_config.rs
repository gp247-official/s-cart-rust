//! The shop settings forms of the configuration hub (ADR-shop-admin-shop-config-hub-tabs): one declarative form
//! per tab over the core form engine. Catalog settings are shared by every store, customer and order settings are
//! a GLOBAL base each store may override, the rest belongs to the store.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-shop-config-into-hub
// @aidlc-story US-SADM-shop-config-scope-levels
// @aidlc-story US-SADM-product-tag-config
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-adr ADR-shop-admin-shop-config-hub-tabs

use gp247_core::admin_shell::domain::config_form::{
    ConfigField, ConfigFormSpec, ConfigLock, ConfigSection, FieldKind, SelectOption,
};
use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::capabilities::{CapabilityRegistry, CaptchaCapability};

use super::tax;
use crate::shop_admin::domain::field_gates::TAX_KEY;
use crate::shop_admin::domain::shop_settings::{
    ALWAYS_ON_CUSTOMER_FIELD, CAPTCHA_PAGES, CUSTOMER_FIELDS, CUSTOMER_VERIFY, FieldSwitch, LAYOUT_SWITCHES,
    LIMIT_RANGE, LIMITS, ORDER_SWITCHES, PRODUCT_FIELDS, PRODUCT_SWITCHES, SENDMAIL_SWITCHES, SETTINGS_GROUP,
    SettingsTab, Switch, UNPAID_CANCEL, UNPAID_CANCEL_RANGE,
};

/// Admin path of the shop settings tab, and its permission URI (as in S-Cart PHP).
pub const SHOP_CONFIG_PATH: &str = "shop_config";
/// Key of the hub tab.
pub const HUB_TAB: &str = "shop";
/// Translation key of the "required" switch of a field row.
pub const REQUIRED_LABEL: &str = "admin.shop_config.required";

/// Choices only the database or the plugin registry knows.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    /// Taxes of the root store: `(id, name)`.
    pub taxes: Vec<(String, String)>,
    /// Ids of the captcha providers installed.
    pub captcha_providers: Vec<String>,
}

/// Loads the choices of `tab` (nothing for tabs without any).
///
/// # Errors
///
/// Container or database failures.
pub async fn choices(tab: SettingsTab) -> laravel::Result<Choices> {
    let mut choices = Choices::default();
    match tab {
        SettingsTab::Product => {
            choices.taxes = tax::of_store(&StoreId::root())
                .await?
                .into_iter()
                .map(|row| (row.id.to_string(), row.name))
                .collect();
        }
        SettingsTab::Captcha => {
            let registry = laravel::resolve::<CapabilityRegistry<CaptchaCapability>>().await?;
            choices.captcha_providers = registry.all().iter().map(|provider| provider.id.clone()).collect();
        }
        _ => {}
    }
    Ok(choices)
}

/// A switch field with its S-Cart PHP default.
fn switch((key, label, default): Switch) -> ConfigField {
    ConfigField::bool(key, label).default_value(default)
}

/// The on / off switch of a field and, when it has one, its "required" switch, filed under `code` and
/// `<code>_required`.
fn field_pair((key, label, on, required, has_required): FieldSwitch, code: &str) -> Vec<ConfigField> {
    let mut fields = vec![ConfigField::bool(key, label).default_value(on).code(code)];
    if has_required {
        fields.push(
            ConfigField::bool(format!("{key}_required"), REQUIRED_LABEL)
                .default_value(required)
                .code(format!("{code}_required")),
        );
    }
    fields
}

/// A section holding `fields`.
fn section(id: &str, title: &str, fields: Vec<ConfigField>) -> ConfigSection {
    fields
        .into_iter()
        .fold(ConfigSection::new(id, title), ConfigSection::field)
}

/// The form of `tab`, with the choices loaded for it.
///
/// AI-DLC: unit shop-admin · story US-SADM-shop-config-into-hub
pub fn spec(tab: SettingsTab, choices: &Choices) -> ConfigFormSpec {
    let form = |code: &str| ConfigFormSpec::new(tab.key(), tab.label(), code).group(SETTINGS_GROUP);
    match tab {
        SettingsTab::Product => {
            let mut taxes = vec![
                SelectOption::new("auto", "admin.shop_config.tax_auto"),
                SelectOption::new("0", "admin.shop_config.tax_none"),
            ];
            taxes.extend(choices.taxes.iter().map(|(id, name)| SelectOption::new(id, name)));
            let mut basic: Vec<ConfigField> = PRODUCT_SWITCHES.into_iter().map(|s| switch(s).global()).collect();
            basic.push(
                ConfigField::new(TAX_KEY, "admin.product.config_manager.tax", FieldKind::Select(taxes))
                    .default_value("auto")
                    .global(),
            );
            let fields = PRODUCT_FIELDS
                .into_iter()
                .flat_map(|field| field_pair(field, "product_config_attribute"))
                .map(ConfigField::global)
                .collect();
            form("product_config")
                .section(section(
                    "product_basic",
                    "admin.shop_config.section_product_basic",
                    basic,
                ))
                .section(section(
                    "product_fields",
                    "admin.shop_config.section_product_fields",
                    fields,
                ))
        }
        SettingsTab::Customer => {
            let fields = CUSTOMER_FIELDS
                .into_iter()
                .flat_map(|field| field_pair(field, "customer_config_attribute"))
                .map(ConfigField::layered)
                .collect();
            form("customer_config")
                .section(section(
                    "customer_general",
                    "admin.shop_config.section_customer_general",
                    vec![switch(CUSTOMER_VERIFY).layered()],
                ))
                .section(section(
                    "customer_fields",
                    "admin.shop_config.section_customer_fields",
                    fields,
                ))
                .lock(
                    ALWAYS_ON_CUSTOMER_FIELD,
                    ConfigLock {
                        value: Some("1".to_string()),
                        reason: "admin.shop_config.address1_always_on".to_string(),
                        url: None,
                    },
                )
        }
        SettingsTab::Order => {
            let mut fields: Vec<ConfigField> = ORDER_SWITCHES
                .into_iter()
                .map(|(key, label, default)| {
                    let field = switch((key, label, default)).layered();
                    if key == "product_buy_out_of_stock" {
                        field.hint("admin.order.product_buy_out_of_stock_note")
                    } else {
                        field
                    }
                })
                .collect();
            let (key, label, default) = UNPAID_CANCEL;
            let (min, max) = UNPAID_CANCEL_RANGE;
            fields.push(
                ConfigField::new(key, label, FieldKind::Number { min, max })
                    .default_value(default)
                    .hint("admin.order.order_unpaid_cancel_minutes_note")
                    .layered(),
            );
            form("order_config").section(section("order", "admin.shop_config.tab_order", fields))
        }
        SettingsTab::Sendmail => form("sendmail_config").section(section(
            "sendmail",
            "admin.shop_config.tab_sendmail",
            SENDMAIL_SWITCHES.into_iter().map(switch).collect(),
        )),
        SettingsTab::Limit => {
            let (min, max) = LIMIT_RANGE;
            let fields = LIMITS
                .into_iter()
                .map(|(key, label, default)| {
                    ConfigField::new(key, label, FieldKind::Number { min, max }).default_value(default)
                })
                .collect();
            form("display_config").section(section("limit", "admin.shop_config.tab_limit", fields))
        }
        SettingsTab::Layout => form("config_layout").section(section(
            "layout",
            "admin.shop_config.tab_layout",
            LAYOUT_SWITCHES.into_iter().map(switch).collect(),
        )),
        SettingsTab::Captcha => {
            let pages = CAPTCHA_PAGES
                .into_iter()
                .map(|(value, label)| SelectOption::new(value, label))
                .collect();
            let mut methods = vec![SelectOption::new("", "admin.shop_config.captcha_none")];
            methods.extend(choices.captcha_providers.iter().map(|id| SelectOption::new(id, id)));
            form("captcha_config").section(section(
                "captcha",
                "admin.shop_config.tab_captcha",
                vec![
                    ConfigField::bool("captcha_mode", "admin.captcha.captcha_mode"),
                    ConfigField::new(
                        "captcha_page",
                        "admin.captcha.captcha_page",
                        FieldKind::Checklist(pages),
                    )
                    .default_value("[]"),
                    ConfigField::new(
                        "captcha_method",
                        "admin.captcha.captcha_method",
                        FieldKind::Select(methods),
                    ),
                ],
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp247_core::admin_shell::domain::config_form::FieldScope;

    #[test]
    fn every_tab_is_a_well_formed_form() {
        let choices = Choices {
            taxes: vec![("7".into(), "VAT".into())],
            captcha_providers: vec!["GoogleCaptcha".into()],
        };
        for tab in SettingsTab::ALL {
            let problems = spec(tab, &choices).problems();
            assert!(problems.is_empty(), "{tab:?}: {problems:?}");
        }
    }

    #[test]
    fn each_tab_writes_the_scope_s_cart_gives_it() {
        let choices = Choices::default();
        let scopes = |tab| -> Vec<FieldScope> {
            let mut scopes: Vec<FieldScope> = spec(tab, &choices).fields().map(|field| field.scope).collect();
            scopes.dedup();
            scopes
        };
        assert_eq!(scopes(SettingsTab::Product), [FieldScope::Global]);
        assert_eq!(scopes(SettingsTab::Customer), [FieldScope::Layered]);
        assert_eq!(scopes(SettingsTab::Order), [FieldScope::Layered]);
        assert_eq!(scopes(SettingsTab::Limit), [FieldScope::Store]);
    }

    #[test]
    fn rows_keep_their_s_cart_codes_and_the_default_tax_offers_auto_and_none() {
        let form = spec(
            SettingsTab::Product,
            &Choices {
                taxes: vec![("7".into(), "VAT".into())],
                ..Choices::default()
            },
        );
        assert_eq!(form.code_of("product_qty_decimal"), "product_config");
        assert_eq!(form.code_of("product_brand"), "product_config_attribute");
        assert_eq!(
            form.code_of("product_brand_required"),
            "product_config_attribute_required"
        );
        let tax = form.fields().find(|field| field.key == TAX_KEY).expect("default tax");
        let FieldKind::Select(options) = &tax.kind else {
            panic!("the default tax is a choice");
        };
        let values: Vec<&str> = options.iter().map(|option| option.value.as_str()).collect();
        assert_eq!(values, ["auto", "0", "7"]);
        let customer = spec(SettingsTab::Customer, &Choices::default());
        assert!(customer.locks.contains_key("customer_address1"));
        assert_eq!(
            customer.code_of("customer_phone_required"),
            "customer_config_attribute_required"
        );
    }
}
