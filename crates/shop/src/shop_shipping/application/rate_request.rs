//! Builds the rate request of a checkout (S-Cart PHP `RateRequestFactory::fromCheckout`): the draft address the
//! shopper typed, the cart lines through the shipping profile, the store's pick-up address and the declared value in
//! the base currency. Digital lines leave both the parcel and the declared value.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-checkout-rates
// @aidlc-story US-shop-shipping-address-codes
// @aidlc-adr ADR-shop-shipping-rate-quote-and-snapshot

use std::collections::BTreeMap;

use gp247_core::kernel::money::round_half_away;
use gp247_core::kernel::store_id::StoreId;
use laravel::numeric::Decimal;

use super::items::{ProductLine, from_product};
use super::settings::{StoreSettings, cod_methods, codes_from_meta};
use crate::compat_foundation::application::currency::base_currency_code;
use crate::shop_shipping::contract::{Money, RateRequest, ShippingAddress};

/// Characters PHP `trim()` removes.
const PHP_TRIM: [char; 6] = [' ', '\t', '\n', '\r', '\0', '\x0B'];

/// One pass of PHP `htmlspecialchars_decode(…, ENT_QUOTES)`: stored addresses are HTML-escaped, typed ones are not.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub fn html_decode(text: &str) -> String {
    const ENTITIES: [(&str, char); 7] = [
        ("&amp;", '&'),
        ("&quot;", '"'),
        ("&#039;", '\''),
        ("&#39;", '\''),
        ("&#x27;", '\''),
        ("&lt;", '<'),
        ("&gt;", '>'),
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        match ENTITIES.iter().find(|(entity, _)| tail.starts_with(entity)) {
            Some((entity, c)) => {
                out.push(*c);
                rest = &tail[entity.len()..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A shop address block (`first_name`, `last_name`, `city`, `address1`…, `address_meta`) as a shipping address.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-address-codes
pub fn address_from_block(block: &BTreeMap<String, String>) -> ShippingAddress {
    let s = |key: &str| {
        html_decode(block.get(key).map(String::as_str).unwrap_or_default())
            .trim_matches(PHP_TRIM)
            .to_string()
    };
    let either = |first: String, second: &str| if first.is_empty() { s(second) } else { first };
    let joined = |a: &str, b: &str| format!("{} {}", s(a), s(b)).trim_matches(PHP_TRIM).to_string();
    ShippingAddress {
        name: either(joined("first_name", "last_name"), "name"),
        phone: s("phone"),
        country: s("country").to_ascii_uppercase(),
        province: either(s("city"), "province"),
        district: s("district"),
        ward: s("ward"),
        line1: either(s("address1"), "line1"),
        line2: either(joined("address2", "address3"), "line2"),
        postcode: s("postcode"),
        email: s("email"),
        company: s("company"),
        codes: block
            .get("address_meta")
            .map(|raw| codes_from_meta(raw))
            .unwrap_or_default(),
    }
}

/// The rate request of a checkout for `store`: `address` is the draft address block, `lines` the cart lines with
/// the value of one unit in the base currency (final price with option prices, as the cart computed it).
///
/// # Errors
///
/// Database or configuration failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
pub async fn from_checkout(
    store: &StoreId,
    address: &BTreeMap<String, String>,
    lines: &[ProductLine],
    payment_method: &str,
    locale: &str,
) -> laravel::Result<RateRequest> {
    let settings = StoreSettings::load(store).await?;
    let base = base_currency_code().await?.unwrap_or_default();
    let mut items = Vec::new();
    let mut total = Decimal::from(0);
    for line in lines {
        let Some(item) = from_product(line, locale, settings.default_weight_grams()).await? else {
            continue;
        };
        total += &item.unit_value.amount * &Decimal::from(item.qty);
        items.push(item);
    }
    let declared = Money::new(round_half_away(&total, 2).normalized(), &base);
    let cod = cod_methods()
        .iter()
        .any(|m| m == payment_method)
        .then(|| declared.clone());
    Ok(RateRequest {
        store_id: store.as_str().to_string(),
        origin: settings.origin(),
        destination: address_from_block(address),
        items,
        declared_value: declared,
        cod_amount: cod,
        payment_method: payment_method.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect()
    }

    #[test]
    fn a_shop_block_becomes_a_shipping_address() {
        let address = address_from_block(&block(&[
            ("first_name", " Nguyễn "),
            ("last_name", "Văn B"),
            ("country", "vn"),
            ("city", "Hà Nội"),
            ("ward", "Phường Ba Đình"),
            ("address1", "1 Hoàng Diệu &amp; 2"),
            ("address2", "Tầng 3"),
            ("address3", ""),
            (
                "address_meta",
                r#"{"provider":"AddressVN","country":"VN","data_version":"2026-11-24","components":{"province":{"code":"01","name":"Hà Nội"}}}"#,
            ),
        ]));
        assert_eq!(address.name, "Nguyễn Văn B");
        assert_eq!(address.country, "VN");
        assert_eq!(address.province, "Hà Nội");
        assert_eq!(address.line1, "1 Hoàng Diệu & 2");
        assert_eq!(address.line2, "Tầng 3");
        assert_eq!(address.codes.components.get("province").map(String::as_str), Some("01"));
        assert_eq!(address.codes.provider, "AddressVN");
    }

    #[test]
    fn missing_parts_fall_back_to_alternate_keys() {
        let address = address_from_block(&block(&[
            ("name", "Shop"),
            ("province", "HCM"),
            ("line1", "x"),
            ("line2", "y"),
        ]));
        assert_eq!((address.name.as_str(), address.province.as_str()), ("Shop", "HCM"));
        assert_eq!((address.line1.as_str(), address.line2.as_str()), ("x", "y"));
        assert!(address.codes.is_empty());
        assert_eq!(html_decode("&amp;amp; &apos; &lt;b&gt;"), "&amp; &apos; <b>");
    }
}
