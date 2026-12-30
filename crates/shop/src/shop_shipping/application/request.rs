//! Identity of a rate request: a SHA-256 of its canonical JSON, used to cache quotes per visit and to tell whether a
//! chosen rate still matches the cart and address (ADR-shop-shipping-rate-quote-and-snapshot §4). The payment
//! method and the COD amount are left out: in version 1 the price does not depend on how the shopper pays, and the
//! payment step comes after the shipping step.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-rate-snapshot
// @aidlc-story US-shop-shipping-address-codes
// @aidlc-adr ADR-shop-shipping-rate-quote-and-snapshot

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::shop_shipping::contract::RateRequest;

/// Fields of a request that do not change its price.
const OUTSIDE_HASH: [&str; 2] = ["payment_method", "cod_amount"];

/// Hex SHA-256 of the canonical JSON of `request` (keys sorted at every level, payment fields left out).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub fn request_hash(request: &RateRequest) -> String {
    let mut value = serde_json::to_value(request).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        for key in OUTSIDE_HASH {
            map.remove(key);
        }
    }
    let canonical = serde_json::to_string(&canonical(value)).unwrap_or_default();
    let digest = Sha256::digest(canonical.as_bytes());
    digest.iter().fold(String::with_capacity(64), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// `value` with object keys in byte order at every level (whatever the JSON map type keeps).
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<String, Value> = map.into_iter().map(|(k, v)| (k, canonical(v))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shop_shipping::contract::{Money, ShippingAddress, ShippingItem};

    fn request() -> RateRequest {
        RateRequest {
            store_id: "1".into(),
            origin: ShippingAddress {
                province: "Hà Nội".into(),
                ..ShippingAddress::default()
            },
            destination: ShippingAddress::default(),
            items: vec![ShippingItem {
                name: "Áo".into(),
                qty: 2,
                weight_grams: 300,
                unit_value: Money::parse("150000", "VND"),
                sku: String::new(),
                length_cm: 0,
                width_cm: 0,
                height_cm: 0,
                product_id: "P1".into(),
                variant: String::new(),
                barcode: String::new(),
                mpn: String::new(),
                brand: String::new(),
                category: String::new(),
                image_url: String::new(),
                meta: Default::default(),
            }],
            declared_value: Money::parse("300000", "VND"),
            cod_amount: None,
            payment_method: String::new(),
        }
    }

    #[test]
    fn the_hash_is_hex_sha256_and_stable() {
        let hash = request_hash(&request());
        assert_eq!(hash.len(), 64);
        assert_eq!(hash, request_hash(&request()));
    }

    #[test]
    fn payment_fields_do_not_change_the_hash() {
        let mut paid = request();
        paid.payment_method = "CashPayment".into();
        paid.cod_amount = Some(Money::parse("300000", "VND"));
        assert_eq!(request_hash(&paid), request_hash(&request()));
    }

    #[test]
    fn address_codes_and_goods_change_the_hash() {
        let mut coded = request();
        coded.destination.codes.components.insert("ward".into(), "00004".into());
        assert_ne!(request_hash(&coded), request_hash(&request()));
        let mut heavier = request();
        heavier.items[0].weight_grams = 301;
        assert_ne!(request_hash(&heavier), request_hash(&request()));
    }
}
