//! Checks before a value-preserving change of base currency (PHP `ShopCurrency::rebase`).
//!
//! The rebase itself (prices × r, every rate ÷ r, new base = 1, old base = the rate the owner typed, flags
//! swapped, one transaction, orders untouched) runs as SQL in the application service, as in PHP.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-base-currency-explicit

use gp247_core::kernel::{DomainError, ExchangeRate};
use laravel::numeric::Decimal;

/// The two currencies a rebase swaps, as stored before the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseRequest<'a> {
    /// Code of the current base currency.
    pub old_base: &'a str,
    /// Code of the currency that becomes the base.
    pub new_base: &'a str,
    /// Whether the new base is offered to customers.
    pub new_base_active: bool,
    /// Current rate of the new base, in units of the old base (`r`).
    pub new_base_rate: &'a Decimal,
    /// Rate the owner gives the outgoing base afterwards.
    pub rate_for_old_base: &'a Decimal,
}

/// Validates a rebase and returns the factor `r` the prices are multiplied by (and every rate divided by).
///
/// Errors: [`DomainError::InvalidValue`] when the target is already the base or inactive, the target's rate
/// is not a valid rate, or the outgoing base is not given a real rate (> 0 and != 1).
///
/// AI-DLC: unit compat-foundation · story US-CMP-base-currency-explicit
pub fn rebase_factor(request: &RebaseRequest<'_>) -> Result<Decimal, DomainError> {
    if request.new_base == request.old_base {
        return Err(DomainError::invalid("currency", "already the base currency"));
    }
    if !request.new_base_active {
        return Err(DomainError::invalid("currency", "must be active to become the base"));
    }
    let outgoing = ExchangeRate::new(request.rate_for_old_base.clone())?;
    if outgoing == ExchangeRate::one() {
        return Err(DomainError::invalid(
            "exchange_rate",
            "the outgoing base needs a real rate (> 0 and != 1)",
        ));
    }
    Ok(ExchangeRate::new(request.new_base_rate.clone())?.value().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn a_rebase_needs_an_active_other_currency_and_a_real_outgoing_rate() {
        let (rate, old) = (d("25000"), d("0.00004"));
        let request = RebaseRequest {
            old_base: "USD",
            new_base: "VND",
            new_base_active: true,
            new_base_rate: &rate,
            rate_for_old_base: &old,
        };
        assert_eq!(rebase_factor(&request).unwrap(), d("25000"));
        assert!(
            rebase_factor(&RebaseRequest {
                new_base: "USD",
                ..request.clone()
            })
            .is_err()
        );
        assert!(
            rebase_factor(&RebaseRequest {
                new_base_active: false,
                ..request.clone()
            })
            .is_err()
        );
        let one = d("1");
        assert!(
            rebase_factor(&RebaseRequest {
                rate_for_old_base: &one,
                ..request.clone()
            })
            .is_err()
        );
        let zero = d("0");
        assert!(
            rebase_factor(&RebaseRequest {
                new_base_rate: &zero,
                ..request
            })
            .is_err()
        );
    }
}
