//! Variables every storefront screen receives, prepared by handlers (templates never query).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-shared-data-map
// @aidlc-adr ADR-frontend-template-dev-materialized-data-map

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::form_state::FormState;

/// The common part of every screen context; flatten it into the screen's own context struct with
/// `#[serde(flatten)]`.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-shared-data-map
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommonContext {
    /// The current store.
    pub store: StoreInfo,
    /// Public configuration values (an allowlist of keys; never secrets).
    pub config: BTreeMap<String, Value>,
    /// Active languages, for the language switcher.
    pub languages: Vec<LanguageItem>,
    /// The display currency.
    pub currency: CurrencyItem,
    /// Active currencies, for the currency switcher.
    pub currencies: Vec<CurrencyItem>,
    /// Menu and footer links.
    pub links: Vec<LinkItem>,
    /// Published pages for menus and footers.
    pub pages: Vec<PageLink>,
    /// Banners of the store.
    pub banners: Vec<BannerItem>,
    /// Feature switches templates may test (`features.wishlist`).
    pub features: BTreeMap<String, bool>,
    /// Whether a customer is signed in.
    pub is_logged_in: bool,
    /// The signed-in customer, when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub customer: Option<CustomerSummary>,
    /// Messages flashed by the previous request.
    pub flash_messages: Vec<FlashMessage>,
    /// Field messages and typed values of the form the previous request refused (never a password).
    #[serde(default)]
    pub form: FormState,
    /// Whether the current language is written right to left.
    pub is_rtl: bool,
    /// Category tree, when the shop is installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub categories_tree: Option<Value>,
    /// Brands, when the shop is installed and a block shows them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brands: Option<Value>,
    /// Item count and total of the cart, when the shop is installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cart_summary: Option<Value>,
    /// Product count of the wish list (`{count}`), when the shop is installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wishlist_summary: Option<Value>,
    /// Product count of the comparison list (`{count}`), when the shop is installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compare_summary: Option<Value>,
    /// Commerce events of this page for a measurement layer (`view_item`, `add_to_cart`…): allowlisted fields, no
    /// personal data; the platform never sends them anywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commerce_events: Vec<Value>,
}

/// Public information about the current store.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StoreInfo {
    /// Store id.
    pub id: String,
    /// Store name.
    pub name: String,
    /// Title shown in the browser.
    pub title: String,
    /// Short description.
    pub description: String,
    /// Logo URL, empty when none.
    pub logo_url: String,
    /// Icon URL (browser tab), empty when none.
    pub icon_url: String,
    /// Contact email.
    pub email: String,
    /// Contact phone.
    pub phone: String,
    /// Postal address.
    pub address: String,
    /// Current locale code.
    pub locale: String,
}

/// A language of the switcher.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LanguageItem {
    /// Locale code.
    pub code: String,
    /// Display name.
    pub name: String,
    /// Flag icon URL, empty when none.
    pub icon_url: String,
    /// URL that switches to this language.
    pub url: String,
    /// Whether it is the current language.
    pub is_current: bool,
}

/// A currency of the switcher, or the display currency.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CurrencyItem {
    /// Currency code.
    pub code: String,
    /// Display name.
    pub name: String,
    /// Symbol.
    pub symbol: String,
    /// URL that switches to this currency (empty for the display currency itself).
    pub url: String,
}

/// A menu or footer link.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LinkItem {
    /// Label.
    pub title: String,
    /// Target URL.
    pub url: String,
    /// `_self` or `_blank`.
    pub target: String,
    /// Link group key (`menu`, `footer`).
    pub group: String,
}

/// A page link.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PageLink {
    /// Page title.
    pub title: String,
    /// Page URL.
    pub url: String,
}

/// A banner.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BannerItem {
    /// Title.
    pub title: String,
    /// Image URL.
    pub image_url: String,
    /// Target URL, empty when none.
    pub url: String,
    /// `_self` or `_blank`.
    pub target: String,
    /// Banner type key (`banner`, `background`…).
    pub kind: String,
}

/// The signed-in customer, as layouts show it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CustomerSummary {
    /// Full name.
    pub name: String,
    /// Email.
    pub email: String,
}

/// A message flashed by the previous request.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FlashMessage {
    /// `success`, `error`, `warning` or `info`.
    pub kind: String,
    /// Translated text.
    pub text: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend_template_dev::domain::data_map::{DataMap, Tag};

    #[test]
    fn serializes_every_common_variable_of_the_data_map() {
        let value = serde_json::to_value(CommonContext::default()).unwrap();
        for var in DataMap::embedded().common.iter().filter(|var| var.tag == Tag::C) {
            assert!(value.get(&var.name).is_some(), "{}", var.name);
        }
    }

    #[test]
    fn the_common_fixture_deserializes_into_the_struct() {
        let fixture = serde_json::Value::Object(DataMap::embedded().common_fixture.clone());
        let context: CommonContext = serde_json::from_value(fixture).unwrap();
        assert!(!context.store.name.is_empty());
    }
}
