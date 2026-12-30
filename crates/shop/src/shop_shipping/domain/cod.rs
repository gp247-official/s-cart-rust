//! Cash on delivery (S-Cart PHP `CodResolver`, `ShipmentService::recordCod`, `ShippingCurrency::convert`; vector
//! `shop-shipping_cod`): the amount a COD shipment collects, and what is recorded when the carrier settles it.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-cod
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use std::collections::BTreeMap;
use std::str::FromStr;

use gp247_core::kernel::money::round_half_away;
use laravel::numeric::Decimal;

use crate::shop_shipping::contract::Money;

/// Payment methods collected on delivery when the shop does not configure them.
pub const DEFAULT_COD_METHODS: [&str; 1] = ["CashPayment"];

/// Decimal places of a converted COD amount.
const COD_PLACES: u32 = 2;

/// Largest difference between carrier and balance that is not reported, in the order currency.
const MISMATCH_TOLERANCE: &str = "0.01";

/// Cash a shipment of an order collects: its balance when `payment_method` is collected on delivery, else zero.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-cod
pub fn cod_prefill(payment_method: &str, cod_methods: &[String], balance: &Decimal) -> Decimal {
    let zero = Decimal::from(0);
    if cod_methods.iter().any(|m| m == payment_method) && *balance > zero {
        balance.clone()
    } else {
        zero
    }
}

/// `money` in currency `to` rounded to `places` (half away from zero) with the shop's exchange rates
/// (`code => units per base`); `None` when a rate is missing or not positive.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-cod
pub fn convert_money(money: &Money, to: &str, rates: &BTreeMap<String, Decimal>, places: u32) -> Option<Money> {
    let to = to.trim().to_ascii_uppercase();
    if money.currency == to {
        return Some(Money::new(round_half_away(&money.amount, places).normalized(), &to));
    }
    let zero = Decimal::from(0);
    let from = rates.get(&money.currency).filter(|r| **r > zero)?;
    let target = rates.get(&to).filter(|r| **r > zero)?;
    let converted = &(&money.amount / from) * target;
    Some(Money::new(round_half_away(&converted, places).normalized(), &to))
}

/// What a settled COD records on the order.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-cod
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodSettlement {
    /// Amount recorded: the carrier amount in the order currency, at most the balance.
    pub amount: Decimal,
    /// Carrier amount in the order currency.
    pub reported: Decimal,
    /// Whether carrier amount and balance differ by more than 0.01 (a history line warns).
    pub mismatch: bool,
}

/// The settlement of `reported` against an order in `order_currency` owing `balance`; `None` when nothing is
/// recorded (no balance, unknown currency, nothing reported).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-cod
pub fn settle(
    reported: &Money,
    order_currency: &str,
    balance: &Decimal,
    rates: &BTreeMap<String, Decimal>,
) -> Option<CodSettlement> {
    let zero = Decimal::from(0);
    if *balance <= zero {
        return None;
    }
    let in_order = convert_money(reported, order_currency, rates, COD_PLACES)?;
    if in_order.amount <= zero {
        return None;
    }
    let amount = if in_order.amount < *balance {
        in_order.amount.clone()
    } else {
        balance.clone()
    };
    let tolerance = Decimal::from_str(MISMATCH_TOLERANCE).unwrap_or_else(|_| Decimal::from(0));
    Some(CodSettlement {
        mismatch: (&in_order.amount - balance).abs() > tolerance,
        amount: amount.normalized(),
        reported: in_order.amount,
    })
}

/// What a carrier collected, in the order currency, when that is more than the order owed (`balance`); `None` otherwise.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-cod
pub fn over_collected(
    reported: &Money,
    order_currency: &str,
    balance: &Decimal,
    rates: &BTreeMap<String, Decimal>,
) -> Option<Decimal> {
    let collected = convert_money(reported, order_currency, rates, COD_PLACES)?.amount;
    let owed = balance.clone().max(Decimal::from(0));
    let tolerance = Decimal::from_str(MISMATCH_TOLERANCE).unwrap_or_else(|_| Decimal::from(0));
    (&collected - &owed > tolerance).then_some(collected)
}

/// Payment transaction id of a settled COD: `<plugin>:<tracking>` (idempotent across every order).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-cod
pub fn transaction_id(plugin_key: &str, tracking_number: &str) -> String {
    format!("{plugin_key}:{tracking_number}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        Decimal::from_str(text).unwrap()
    }

    #[test]
    fn php_cod_vector() {
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/vectors/shop-shipping_cod.json")).unwrap();
        for case in doc["cases"].as_array().unwrap() {
            let (input, expected) = (&case["input"], &case["expected"]);
            let rates: BTreeMap<String, Decimal> = input["rates"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), d(v.as_str().unwrap())))
                .collect();
            let reported = Money::parse(
                input["reported_amount"].as_str().unwrap(),
                input["reported_currency"].as_str().unwrap(),
            );
            let got = settle(
                &reported,
                input["order_currency"].as_str().unwrap(),
                &d(input["balance"].as_str().unwrap()),
                &rates,
            );
            let name = case["name"].as_str().unwrap();
            if expected["record"].as_bool().unwrap() {
                let got = got.unwrap_or_else(|| panic!("{name}: should record"));
                assert_eq!(
                    got.amount,
                    d(expected["amount"].as_str().unwrap()).normalized(),
                    "{name}"
                );
                assert_eq!(
                    got.reported,
                    d(expected["in_order_currency"].as_str().unwrap()).normalized(),
                    "{name}"
                );
                assert_eq!(got.mismatch, expected["mismatch"].as_bool().unwrap(), "{name}");
            } else {
                assert!(got.is_none(), "{name}");
            }
        }
    }

    #[test]
    fn prefill_is_the_balance_of_cod_orders_only() {
        let methods = vec!["CashPayment".to_string()];
        assert_eq!(cod_prefill("CashPayment", &methods, &d("150000")), d("150000"));
        assert_eq!(cod_prefill("BankTransfer", &methods, &d("150000")), d("0"));
        assert_eq!(cod_prefill("CashPayment", &methods, &d("-5")), d("0"));
        assert_eq!(transaction_id("GHTK", "S1"), "GHTK:S1");
    }
}
