//! Price a shopper pays for one unit: the running promotion price or the list price, plus the add-on prices of
//! the chosen attributes; and the figures cards show (old price, percent off). Kept to S-Cart PHP's rules
//! (`ShopProduct::getFinalPrice`, `cart_store.php`), checked with the shared vectors.
// @aidlc-unit storefront
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-storefront-currency-display-precision
// @aidlc-adr ADR-storefront-effective-price-and-cart-line

use gp247_core::kernel::round_half_away;
use laravel::numeric::Decimal;
use laravel::time::civil::DateTime;

/// The promotion row of a product (`gp247_shop_product_promotion`).
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Promotion {
    /// Promotion price.
    pub price: Decimal,
    /// `status_promotion`; only `1` switches the promotion on.
    pub status: i32,
    /// First moment of the promotion, inclusive.
    pub starts: Option<DateTime>,
    /// Last day of the promotion: the promotion runs through that whole day, whatever its time of day.
    pub ends: Option<DateTime>,
}

impl Promotion {
    /// Whether the promotion runs at `now` (app time zone): on, started, and its end day not past.
    ///
    /// AI-DLC: unit storefront · story US-LW-order-line-effective-price
    pub fn is_running(&self, now: DateTime) -> bool {
        self.status == 1
            && self.ends.is_none_or(|ends| ends.date() >= now.date())
            && self.starts.is_none_or(|starts| starts <= now)
    }
}

/// Prices of a product at one moment.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductPrice {
    /// List price (`price`).
    pub list: Decimal,
    /// Price charged before attributes: the running promotion price as stored (even 0 or above the list price,
    /// as in PHP), else the list price.
    pub final_price: Decimal,
    /// Whether a promotion runs.
    pub promotion_running: bool,
}

impl ProductPrice {
    /// Prices of a product with list price `list` and promotion `promotion` at `now`.
    ///
    /// AI-DLC: unit storefront · story US-LW-order-line-effective-price
    pub fn at(list: Decimal, promotion: Option<&Promotion>, now: DateTime) -> Self {
        match promotion.filter(|promotion| promotion.is_running(now)) {
            Some(promotion) => Self {
                list,
                final_price: promotion.price.clone(),
                promotion_running: true,
            },
            None => Self {
                final_price: list.clone(),
                list,
                promotion_running: false,
            },
        }
    }

    /// Unit price with the add-on prices of the chosen attribute options (base currency).
    ///
    /// AI-DLC: unit storefront · story US-LW-order-line-effective-price
    pub fn unit_price<'a>(&self, add_prices: impl IntoIterator<Item = &'a Decimal>) -> Decimal {
        add_prices
            .into_iter()
            .fold(self.final_price.clone(), |total, add| total + add)
    }

    /// The struck-through list price shown when it differs from the final price.
    ///
    /// AI-DLC: unit storefront · story US-storefront-currency-display-precision
    pub fn old_price(&self) -> Option<Decimal> {
        (self.list != self.final_price).then(|| self.list.clone())
    }

    /// Percent off the list price, rounded half away from zero (negative when the promotion is dearer); `None` for
    /// a list price of zero or less, where PHP divides by zero.
    ///
    /// WHY exact decimals: PHP computes in floats and pre-rounds to 15 digits, which equals exact arithmetic except
    /// for rare cent pairs (1.20 → 1.11 shows 7 in PHP, 8 here); recorded in the vector file as known quirks.
    ///
    /// AI-DLC: unit storefront · story US-storefront-currency-display-precision
    pub fn percent_off(&self) -> Option<i64> {
        if self.list <= Decimal::from(0) {
            return None;
        }
        round_half_away(
            &((self.list.clone() - &self.final_price) * Decimal::from(100) / &self.list),
            0,
        )
        .to_i64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decimal(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    fn time(text: &str) -> DateTime {
        text.parse().unwrap()
    }

    fn promotion(price: &str, starts: Option<&str>, ends: Option<&str>) -> Promotion {
        Promotion {
            price: decimal(price),
            status: 1,
            starts: starts.map(time),
            ends: ends.map(time),
        }
    }

    #[test]
    fn a_promotion_runs_through_its_whole_end_day() {
        let running = promotion("80", None, Some("2026-12-09 00:00:00"));
        assert!(running.is_running(time("2026-12-09 23:59:59")));
        assert!(!running.is_running(time("2026-12-10 00:00:00")));
    }

    #[test]
    fn a_promotion_starts_at_its_start_time_inclusive() {
        let later = promotion("80", Some("2026-12-09 10:00:00"), None);
        assert!(later.is_running(time("2026-12-09 10:00:00")));
        assert!(!later.is_running(time("2026-12-09 09:59:59")));
    }

    #[test]
    fn unit_price_adds_attribute_prices_to_the_final_price() {
        let price = ProductPrice::at(
            decimal("100"),
            Some(&promotion("80", None, None)),
            time("2026-12-09 10:00:00"),
        );
        assert_eq!(price.unit_price(&[decimal("10"), decimal("5.50")]), decimal("95.50"));
        assert_eq!(price.old_price(), Some(decimal("100")));
        assert_eq!(price.percent_off(), Some(20));
    }

    #[test]
    fn a_zero_list_price_has_no_percent() {
        assert_eq!(
            ProductPrice::at(Decimal::from(0), None, time("2026-12-09 10:00:00")).percent_off(),
            None
        );
    }
}
