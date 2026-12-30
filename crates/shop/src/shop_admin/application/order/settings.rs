//! Shop settings the order services read: the store's own value, else the GLOBAL one (S-Cart PHP `gp247_config`), else
//! the value S-Cart PHP seeds at install. The shop seeds these keys on GLOBAL, so reading the store alone would leave
//! every switch off (no stock check, whole quantities ignored).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-stock-parity
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-shop-admin-order-service-layer

use std::collections::BTreeMap;

use gp247_core::kernel::StoreId;
use laravel::db;
use laravel::numeric::Decimal;

use crate::compat_foundation::application::settings::{effective, is_on};
use crate::compat_foundation::domain::stock_policy::SaleSettings;

/// Settings of one store.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-stock-parity
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderSettings {
    values: BTreeMap<String, String>,
}

impl OrderSettings {
    /// Settings of `store`.
    ///
    /// # Errors
    ///
    /// Configuration read failures.
    ///
    /// AI-DLC: unit shop-admin · story US-SADM-order-stock-parity
    pub async fn load(store: &StoreId) -> laravel::Result<Self> {
        Ok(Self {
            values: effective(store).await?,
        })
    }

    /// Whether switch `key` is on; `seeded` when it was never stored.
    fn on(&self, key: &str, seeded: bool) -> bool {
        self.values.get(key).map_or(seeded, |value| value.trim() == "1")
    }

    /// Stock and sale rules.
    pub fn sale(&self) -> SaleSettings {
        SaleSettings {
            show_price: self.on("product_price", true),
            preorder: self.on("product_preorder", true),
            sell_out_of_stock: self.on("product_buy_out_of_stock", true),
            manage_stock: self.on("product_stock", true),
        }
    }

    /// Quantities may have decimals.
    pub fn decimal_quantities(&self) -> bool {
        self.on("product_qty_decimal", false)
    }

    /// A payment method must be chosen.
    pub fn needs_payment_method(&self) -> bool {
        is_on(&self.values, "use_payment")
    }

    /// A shipping method must be chosen.
    pub fn needs_shipping_method(&self) -> bool {
        is_on(&self.values, "use_shipping")
    }

    /// Whether the customer field `field` is shown (first name always is; email and address line 1 are seeded on).
    pub fn shows(&self, field: &str) -> bool {
        let key = field.replace("last_name", "lastname");
        field == "first_name"
            || self.on(
                &format!("customer_{key}"),
                matches!(field, "email" | "address1" | "address2"),
            )
    }

    /// Whether the customer field `field` is shown and required.
    pub fn requires(&self, field: &str) -> bool {
        let key = field.replace("last_name", "lastname");
        field == "first_name" || (self.shows(field) && self.on(&format!("customer_{key}_required"), false))
    }

    /// Tax rates in percent of products by their stored `tax_id` (S-Cart PHP `ShopProduct::getTaxId`): nothing is taxed
    /// unless `product_tax` names an existing tax, which is then the rate of `auto`.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit shop-admin · story US-SADM-order-create-line-normalization
    pub async fn tax_rates(&self) -> laravel::Result<BTreeMap<String, Decimal>> {
        let taxes: Vec<(String, Decimal)> = db::query!("SELECT id::text, COALESCE(value, 0) FROM gp247_shop_tax")
            .select_as()
            .await?;
        Ok(self.rates_from(taxes))
    }

    /// The rates of `taxes` as [`Self::tax_rates`] answers them.
    fn rates_from(&self, taxes: Vec<(String, Decimal)>) -> BTreeMap<String, Decimal> {
        let mut rates: BTreeMap<String, Decimal> = taxes.into_iter().collect();
        match self
            .values
            .get("product_tax")
            .and_then(|id| rates.get(id.trim()))
            .cloned()
        {
            Some(default) => {
                rates.insert("auto".into(), default);
                rates
            }
            None => BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(rows: &[(&str, &str)]) -> OrderSettings {
        OrderSettings {
            values: rows.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect(),
        }
    }

    #[test]
    fn the_seeded_default_applies_to_a_switch_never_stored() {
        let one = Decimal::from(1);
        let strict = settings(&[("product_stock", "1"), ("product_buy_out_of_stock", "0")]);
        assert!(strict.sale().enforces_stock(&one));
        assert!(
            !OrderSettings::default().sale().enforces_stock(&one),
            "S-Cart seeds overselling on"
        );
        assert!(!OrderSettings::default().decimal_quantities());
    }

    #[test]
    fn a_customer_field_is_required_only_while_it_is_shown() {
        let on = settings(&[("customer_lastname", "1"), ("customer_lastname_required", "1")]);
        assert!(on.requires("last_name"));
        assert!(!settings(&[("customer_lastname_required", "1")]).requires("last_name"));
        assert!(OrderSettings::default().requires("first_name"));
        assert!(OrderSettings::default().shows("email") && !OrderSettings::default().shows("phone"));
        assert!(!OrderSettings::default().needs_payment_method() && !OrderSettings::default().needs_shipping_method());
    }

    #[test]
    fn auto_takes_the_default_tax_and_nothing_is_taxed_without_one() {
        let taxes = vec![
            ("1".to_string(), Decimal::from(5)),
            ("2".to_string(), Decimal::from(10)),
        ];
        let rates = settings(&[("product_tax", "2")]).rates_from(taxes.clone());
        assert_eq!(rates.get("auto"), Some(&Decimal::from(10)));
        assert_eq!(rates.get("1"), Some(&Decimal::from(5)));
        assert_eq!(rates.get("0"), None);
        for off in ["none", "0", "99"] {
            assert!(
                settings(&[("product_tax", off)]).rates_from(taxes.clone()).is_empty(),
                "{off}"
            );
        }
    }
}
