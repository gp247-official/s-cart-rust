//! The 26 storefront screens a template renders, with their layout key and view file (PHP data map ids).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-shared-data-map
// @aidlc-adr ADR-frontend-template-dev-materialized-data-map
// @aidlc-adr ADR-frontend-template-dev-screen-resolution-fallback

use std::fmt;

use serde::{Deserialize, Serialize};

/// A storefront screen, identified as in the shared data map (`F01` … `U04`).
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-shared-data-map
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ScreenId {
    /// F01 home page.
    Home,
    /// F02 static page.
    PageDetail,
    /// F03 search (pages).
    FrontSearch,
    /// F04 not found.
    NotFound,
    /// S01 product list.
    ProductList,
    /// S02 product detail.
    ProductDetail,
    /// S03 product search.
    ShopSearch,
    /// S04 cart.
    Cart,
    /// S05 checkout.
    Checkout,
    /// S06 checkout confirmation (optional screen).
    CheckoutConfirm,
    /// S07 order placed.
    OrderSuccess,
    /// S08 wishlist.
    Wishlist,
    /// S09 product comparison.
    Compare,
    /// S10 category or brand list.
    ItemList,
    /// S11 paying a payment request.
    PaymentRequest,
    /// A01 account dashboard.
    AccountIndex,
    /// A02 order history.
    OrderList,
    /// A03 order detail.
    OrderDetail,
    /// A04 address list.
    AddressList,
    /// A05 profile update.
    ChangeInformation,
    /// A06 password change.
    ChangePassword,
    /// A07 email verification.
    Verify,
    /// U01 sign in.
    Login,
    /// U02 registration.
    Register,
    /// U03 forgotten password.
    Forgot,
    /// U04 password reset.
    Reset,
}

/// `(screen, data map id, layout key, view file)`; the view tree mirrors the PHP template tree.
const SCREENS: [(ScreenId, &str, Option<&str>, &str); 26] = [
    (ScreenId::Home, "F01", Some("front_home"), "screen/home.html"),
    (
        ScreenId::PageDetail,
        "F02",
        Some("front_page_detail"),
        "screen/page_detail.html",
    ),
    (
        ScreenId::FrontSearch,
        "F03",
        Some("front_search"),
        "screen/front_search.html",
    ),
    (ScreenId::NotFound, "F04", None, "screen/notfound.html"),
    (
        ScreenId::ProductList,
        "S01",
        Some("shop_product_list"),
        "screen/shop_product_list.html",
    ),
    (
        ScreenId::ProductDetail,
        "S02",
        Some("shop_product_detail"),
        "screen/shop_product_detail.html",
    ),
    (
        ScreenId::ShopSearch,
        "S03",
        Some("shop_search"),
        "screen/shop_search.html",
    ),
    (ScreenId::Cart, "S04", Some("shop_cart"), "screen/shop_cart.html"),
    (
        ScreenId::Checkout,
        "S05",
        Some("shop_checkout"),
        "screen/shop_checkout.html",
    ),
    (
        ScreenId::CheckoutConfirm,
        "S06",
        Some("shop_checkout_confirm"),
        "screen/shop_checkout_confirm.html",
    ),
    (
        ScreenId::OrderSuccess,
        "S07",
        Some("shop_order_success"),
        "screen/shop_order_success.html",
    ),
    (
        ScreenId::Wishlist,
        "S08",
        Some("shop_wishlist"),
        "screen/shop_wishlist.html",
    ),
    (
        ScreenId::Compare,
        "S09",
        Some("shop_compare"),
        "screen/shop_compare.html",
    ),
    (
        ScreenId::ItemList,
        "S10",
        Some("shop_item_list"),
        "screen/shop_item_list.html",
    ),
    (
        ScreenId::PaymentRequest,
        "S11",
        None,
        "screen/shop_payment_request.html",
    ),
    (
        ScreenId::AccountIndex,
        "A01",
        Some("shop_profile"),
        "account/index.html",
    ),
    (
        ScreenId::OrderList,
        "A02",
        Some("shop_profile"),
        "account/order_list.html",
    ),
    (
        ScreenId::OrderDetail,
        "A03",
        Some("shop_profile"),
        "account/order_detail.html",
    ),
    (
        ScreenId::AddressList,
        "A04",
        Some("shop_profile"),
        "account/address_list.html",
    ),
    (
        ScreenId::ChangeInformation,
        "A05",
        Some("shop_profile"),
        "account/change_infomation.html",
    ),
    (
        ScreenId::ChangePassword,
        "A06",
        Some("shop_profile"),
        "account/change_password.html",
    ),
    (ScreenId::Verify, "A07", None, "account/verify.html"),
    (ScreenId::Login, "U01", Some("shop_auth"), "auth/login.html"),
    (ScreenId::Register, "U02", Some("shop_auth"), "auth/register.html"),
    (ScreenId::Forgot, "U03", Some("shop_auth"), "auth/forgot.html"),
    (ScreenId::Reset, "U04", Some("shop_auth"), "auth/shop_reset.html"),
];

impl ScreenId {
    /// Every screen, in data map order.
    pub const ALL: [ScreenId; 26] = {
        let mut all = [ScreenId::Home; 26];
        let mut index = 0;
        while index < 26 {
            all[index] = SCREENS[index].0;
            index += 1;
        }
        all
    };

    fn row(self) -> &'static (ScreenId, &'static str, Option<&'static str>, &'static str) {
        // WHY indexing: SCREENS lists the variants in declaration order (a test checks it).
        &SCREENS[self as usize]
    }

    /// Data map id (`F01`).
    pub fn code(self) -> &'static str {
        self.row().1
    }

    /// Layout key (`layout_page`), or `None` for screens rendered without the main layout blocks.
    pub fn layout_page(self) -> Option<&'static str> {
        self.row().2
    }

    /// View file inside `views/` (`screen/home.html`).
    pub fn view(self) -> &'static str {
        self.row().3
    }

    /// The screen with data map id `code`.
    pub fn from_code(code: &str) -> Option<Self> {
        SCREENS.iter().find(|row| row.1 == code).map(|row| row.0)
    }

    /// The screen rendered by view file `view` (`screen/home.html`).
    pub fn from_view(view: &str) -> Option<Self> {
        SCREENS.iter().find(|row| row.3 == view).map(|row| row.0)
    }
}

impl TryFrom<String> for ScreenId {
    type Error = String;

    fn try_from(code: String) -> Result<Self, Self::Error> {
        Self::from_code(&code).ok_or_else(|| format!("`{code}` is not a screen"))
    }
}

impl From<ScreenId> for String {
    fn from(screen: ScreenId) -> Self {
        screen.code().to_string()
    }
}

impl fmt::Display for ScreenId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_in_declaration_order() {
        for (index, row) in SCREENS.iter().enumerate() {
            assert_eq!(row.0 as usize, index, "{}", row.1);
        }
    }

    #[test]
    fn has_26_unique_screens() {
        let mut codes: Vec<_> = ScreenId::ALL.iter().map(|s| s.code()).collect();
        let mut views: Vec<_> = ScreenId::ALL.iter().map(|s| s.view()).collect();
        codes.dedup();
        views.sort_unstable();
        views.dedup();
        assert_eq!((codes.len(), views.len()), (26, 26));
    }

    #[test]
    fn looks_up_by_code_and_view() {
        assert_eq!(ScreenId::from_code("S02"), Some(ScreenId::ProductDetail));
        assert_eq!(ScreenId::from_view("auth/shop_reset.html"), Some(ScreenId::Reset));
        assert_eq!(ScreenId::from_code("X99"), None);
        assert_eq!(ScreenId::NotFound.layout_page(), None);
        assert_eq!(ScreenId::Home.to_string(), "F01");
    }
}
