//! The shop settings of the configuration hub (ADR-shop-admin-shop-config-hub-tabs): the seven tabs, their keys,
//! S-Cart PHP defaults and codes, in the order the screen shows them (declared here, not left to row order in the
//! database). Catalog switches seeded by the catalog (`field_gates::CONFIG_SEED`) are listed, not redefined.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-shop-config-into-hub
// @aidlc-story US-SADM-shop-config-scope-levels
// @aidlc-story US-SADM-address-city-district
// @aidlc-adr ADR-shop-admin-shop-config-hub-tabs

use super::field_gates::ConfigSeed;

/// `group` of every shop setting row.
pub const SETTINGS_GROUP: &str = "gp247_cart";

/// A tab of the shop settings.
///
/// AI-DLC: unit shop-admin · story US-SADM-shop-config-into-hub
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    /// Catalog switches, shared by every store (root store only).
    Product,
    /// Customer fields, a GLOBAL base each store may override.
    Customer,
    /// Order switches, a GLOBAL base each store may override.
    Order,
    /// Mails the store sends.
    Sendmail,
    /// How many items the storefront lists.
    Limit,
    /// Header links of the storefront.
    Layout,
    /// Captcha of the storefront forms.
    Captcha,
}

impl SettingsTab {
    /// Every tab, in display order.
    pub const ALL: [Self; 7] = [
        Self::Product,
        Self::Customer,
        Self::Order,
        Self::Sendmail,
        Self::Limit,
        Self::Layout,
        Self::Captcha,
    ];

    /// URL segment and `data-testid` part.
    pub fn key(self) -> &'static str {
        match self {
            Self::Product => "product",
            Self::Customer => "customer",
            Self::Order => "order",
            Self::Sendmail => "sendmail",
            Self::Limit => "limit",
            Self::Layout => "layout",
            Self::Captcha => "captcha",
        }
    }

    /// The tab named `key`.
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == key)
    }

    /// Translation key of the tab's name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Product => "admin.shop_config.tab_product",
            Self::Customer => "admin.shop_config.tab_customer",
            Self::Order => "admin.shop_config.tab_order",
            Self::Sendmail => "admin.shop_config.tab_sendmail",
            Self::Limit => "admin.shop_config.tab_limit",
            Self::Layout => "admin.shop_config.tab_layout",
            Self::Captcha => "admin.shop_config.tab_captcha",
        }
    }

    /// Whether only the root store sees the tab (its settings are shared by every store).
    pub fn root_only(self) -> bool {
        self == Self::Product
    }

    /// Tabs an administrator sees: all of them from the root store, all but the shared ones elsewhere.
    pub fn visible(root: bool) -> Vec<Self> {
        Self::ALL.into_iter().filter(|tab| root || !tab.root_only()).collect()
    }
}

/// A switch: `(key, label, default)`.
pub type Switch = (&'static str, &'static str, &'static str);

/// Catalog switches of the product tab (code `product_config`), in S-Cart PHP order.
pub const PRODUCT_SWITCHES: [Switch; 6] = [
    (
        "product_qty_decimal",
        "admin.product.config_manager.product_qty_decimal",
        "0",
    ),
    (
        "product_use_button_compare",
        "admin.product.config_manager.product_use_button_compare",
        "1",
    ),
    (
        "product_use_button_wishlist",
        "admin.product.config_manager.product_use_button_wishlist",
        "1",
    ),
    (
        "product_use_button_add_to_cart",
        "admin.product.config_manager.product_use_button_add_to_cart",
        "1",
    ),
    (
        "show_date_available",
        "admin.product.config_manager.show_date_available",
        "1",
    ),
    (
        "product_display_out_of_stock",
        "admin.product.config_manager.product_display_out_of_stock",
        "1",
    ),
];

/// A field with an on / off switch and, when `has_required`, a "required" switch `<key>_required`:
/// `(key, label, default on, default required, has_required)`.
pub type FieldSwitch = (&'static str, &'static str, &'static str, &'static str, bool);

/// Product fields of the product tab (codes `product_config_attribute[_required]`).
pub const PRODUCT_FIELDS: [FieldSwitch; 13] = [
    ("product_brand", "admin.product.config_manager.brand", "1", "0", true),
    (
        "product_supplier",
        "admin.product.config_manager.supplier",
        "1",
        "0",
        true,
    ),
    ("product_price", "admin.product.config_manager.price", "1", "1", true),
    ("product_cost", "admin.product.config_manager.cost", "1", "0", true),
    (
        "product_promotion",
        "admin.product.config_manager.promotion",
        "1",
        "0",
        true,
    ),
    ("product_stock", "admin.product.config_manager.stock", "1", "0", true),
    ("product_kind", "admin.product.config_manager.kind", "1", "0", false),
    ("product_type", "admin.product.config_manager.type", "1", "0", true),
    ("product_tags", "admin.product.config_manager.tags", "1", "0", true),
    (
        "product_attribute",
        "admin.product.config_manager.attribute",
        "1",
        "0",
        true,
    ),
    (
        "product_available",
        "admin.product.config_manager.available",
        "1",
        "0",
        true,
    ),
    ("product_weight", "admin.product.config_manager.weight", "1", "0", true),
    ("product_length", "admin.product.config_manager.length", "1", "0", true),
];

/// Customer fields of the customer tab (codes `customer_config_attribute[_required]`), in the order the customer
/// forms show them: last name, city, district, the three address lines, then the rest. The first name is always
/// shown and required, so it has no row.
pub const CUSTOMER_FIELDS: [FieldSwitch; 16] = [
    (
        "customer_lastname",
        "admin.customer.config_manager.lastname",
        "0",
        "0",
        true,
    ),
    ("customer_city", "admin.customer.config_manager.city", "0", "0", true),
    (
        "customer_district",
        "admin.customer.config_manager.district",
        "0",
        "0",
        true,
    ),
    ("customer_ward", "admin.customer.config_manager.ward", "0", "0", true),
    (
        "customer_address1",
        "admin.customer.config_manager.address1",
        "1",
        "1",
        true,
    ),
    (
        "customer_address2",
        "admin.customer.config_manager.address2",
        "1",
        "0",
        true,
    ),
    (
        "customer_address3",
        "admin.customer.config_manager.address3",
        "0",
        "0",
        true,
    ),
    ("customer_email", "admin.customer.config_manager.email", "1", "0", true),
    ("customer_phone", "admin.customer.config_manager.phone", "0", "0", true),
    (
        "customer_company",
        "admin.customer.config_manager.company",
        "0",
        "0",
        true,
    ),
    (
        "customer_postcode",
        "admin.customer.config_manager.postcode",
        "0",
        "0",
        true,
    ),
    (
        "customer_country",
        "admin.customer.config_manager.country",
        "0",
        "0",
        true,
    ),
    (
        "customer_birthday",
        "admin.customer.config_manager.birthday",
        "0",
        "0",
        true,
    ),
    ("customer_sex", "admin.customer.config_manager.sex", "0", "0", true),
    ("customer_group", "admin.customer.config_manager.group", "0", "0", true),
    (
        "customer_name_kana",
        "admin.customer.config_manager.name_kana",
        "0",
        "0",
        true,
    ),
];

/// The customer field whose switch is fixed on (every address needs its first line).
pub const ALWAYS_ON_CUSTOMER_FIELD: &str = "customer_address1";

/// Switch of the customer tab outside the field table (code `customer_config`).
pub const CUSTOMER_VERIFY: Switch = ("customer_verify", "admin.customer.config_manager.customer_verify", "0");

/// Switches of the order tab (code `order_config`); `use_shipping` lives on the shipping tab.
pub const ORDER_SWITCHES: [Switch; 4] = [
    ("product_buy_out_of_stock", "admin.order.product_buy_out_of_stock", "1"),
    // WHY: on, as the payment step's own seed sets it; two seeds of one key must not depend on their order.
    ("use_payment", "admin.order.use_payment", "1"),
    ("product_preorder", "admin.order.product_preorder", "1"),
    ("shop_allow_guest", "admin.order.shop_allow_guest", "1"),
];
/// Minutes an order to pay online may stay unpaid before it is canceled (`0`: never). Rust only: S-Cart PHP keeps such
/// orders, and the goods they hold, for ever.
pub const UNPAID_CANCEL: Switch = (
    "order_unpaid_cancel_minutes",
    "admin.order.order_unpaid_cancel_minutes",
    "1440",
);
/// Smallest and largest value of [`UNPAID_CANCEL`] (30 days).
pub const UNPAID_CANCEL_RANGE: (i64, i64) = (0, 43_200);

/// Switches of the mail tab (code `sendmail_config`).
pub const SENDMAIL_SWITCHES: [Switch; 3] = [
    (
        "order_success_to_customer",
        "admin.sendmail_config.order_success_to_cutomer",
        "0",
    ),
    (
        "order_success_to_admin",
        "admin.sendmail_config.order_success_to_admin",
        "0",
    ),
    ("welcome_customer", "admin.sendmail_config.welcome_customer", "0"),
];

/// Numbers of the limit tab (code `display_config`): `(key, label, default)`.
pub const LIMITS: [Switch; 6] = [
    ("product_top", "store.display.product_top", "20"),
    ("product_list", "store.display.list_product", "20"),
    ("product_relation", "store.display.relation_product", "5"),
    ("product_viewed", "store.display.viewed_product", "5"),
    ("item_list", "store.display.item_list", "20"),
    ("item_top", "store.display.item_top", "20"),
];
/// Smallest and largest number of a limit (C13; S-Cart PHP accepted any text).
pub const LIMIT_RANGE: (i64, i64) = (1, 1000);

/// Switches of the layout tab (code `config_layout`).
pub const LAYOUT_SWITCHES: [Switch; 4] = [
    ("link_account", "admin.config_layout.link_account", "1"),
    ("link_language", "admin.config_layout.link_language", "1"),
    ("link_currency", "admin.config_layout.link_currency", "1"),
    ("link_cart", "admin.config_layout.link_cart", "1"),
];

/// Storefront forms a captcha may guard (`captcha_page`): `(value, label)`.
pub const CAPTCHA_PAGES: [(&str, &str); 6] = [
    ("register", "admin.captcha.page_register"),
    ("forgot", "admin.captcha.page_forgot"),
    ("checkout", "admin.captcha.page_checkout"),
    ("contact", "admin.captcha.page_contact"),
    ("privacy", "admin.captcha.page_privacy"),
    ("review", "admin.captcha.page_review"),
];

/// Settings seeded into the GLOBAL row (the base every store inherits) that the catalog seed does not cover.
///
/// AI-DLC: unit shop-admin · story US-SADM-shop-config-scope-levels
pub fn global_seed() -> Vec<ConfigSeed> {
    let mut rows: Vec<ConfigSeed> = Vec::new();
    for (key, label, default) in PRODUCT_SWITCHES {
        rows.push(("product_config", key, default, 0, label));
    }
    for (key, label, on, _, _) in CUSTOMER_FIELDS {
        rows.push(("customer_config_attribute", key, on, 0, label));
    }
    rows.push((
        "customer_config",
        CUSTOMER_VERIFY.0,
        CUSTOMER_VERIFY.2,
        0,
        CUSTOMER_VERIFY.1,
    ));
    for (key, label, default) in ORDER_SWITCHES {
        rows.push(("order_config", key, default, 0, label));
    }
    rows.push(("order_config", UNPAID_CANCEL.0, UNPAID_CANCEL.2, 0, UNPAID_CANCEL.1));
    rows
}

/// `<key>_required` rows of the customer fields, seeded into the GLOBAL row: `(key, default)`.
pub fn global_required_seed() -> Vec<(String, &'static str)> {
    CUSTOMER_FIELDS
        .iter()
        .map(|(key, _, _, required, _)| (format!("{key}_required"), *required))
        .collect()
}

/// Settings seeded into the root store's own row (S-Cart PHP `DataShopDefaultSeeder`).
pub fn store_seed() -> Vec<ConfigSeed> {
    let mut rows: Vec<ConfigSeed> = Vec::new();
    for (key, label, default) in SENDMAIL_SWITCHES {
        rows.push(("sendmail_config", key, default, 0, label));
    }
    for (key, label, default) in LIMITS {
        rows.push(("display_config", key, default, 0, label));
    }
    for (key, label, default) in LAYOUT_SWITCHES {
        rows.push(("config_layout", key, default, 0, label));
    }
    rows.push(("captcha_config", "captcha_mode", "0", 20, "admin.captcha.captcha_mode"));
    rows.push(("captcha_config", "captcha_page", "[]", 10, "admin.captcha.captcha_page"));
    rows.push((
        "captcha_config",
        "captcha_method",
        "",
        0,
        "admin.captcha.captcha_method",
    ));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_tab_is_hidden_outside_the_root_store() {
        assert_eq!(SettingsTab::visible(true).len(), 7);
        let store = SettingsTab::visible(false);
        assert_eq!(store.first(), Some(&SettingsTab::Customer));
        assert!(!store.contains(&SettingsTab::Product));
        assert_eq!(SettingsTab::parse("limit"), Some(SettingsTab::Limit));
        assert_eq!(SettingsTab::parse("shipping"), None);
    }

    #[test]
    fn customer_fields_follow_the_form_order_and_seed_their_php_defaults() {
        let keys: Vec<&str> = CUSTOMER_FIELDS.iter().map(|field| field.0).take(7).collect();
        assert_eq!(
            keys,
            [
                "customer_lastname",
                "customer_city",
                "customer_district",
                "customer_ward",
                "customer_address1",
                "customer_address2",
                "customer_address3"
            ]
        );
        let seed = global_seed();
        assert!(seed.contains(&(
            "customer_config_attribute",
            "customer_email",
            "1",
            0,
            "admin.customer.config_manager.email"
        )));
        assert!(seed.iter().any(|row| row.1 == "shop_allow_guest" && row.2 == "1"));
        let required = global_required_seed();
        assert!(required.contains(&("customer_address1_required".to_string(), "1")));
        assert!(required.contains(&("customer_phone_required".to_string(), "0")));
        assert_eq!(store_seed().len(), 3 + 6 + 4 + 3);
    }
}
