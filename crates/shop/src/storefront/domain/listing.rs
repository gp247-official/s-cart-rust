//! Shopper-chosen listing options read from the query string: the sort allowlist of S-Cart PHP
//! (`ShopProduct::storefrontSort`) and the price range `min__max` (whole numbers in the display currency).
// @aidlc-unit storefront
// @aidlc-story US-LW-005
// @aidlc-adr ADR-storefront-catalog-read-model

use gp247_core::kernel::round_half_away;
use laravel::numeric::Decimal;

/// Most digits a price bound may have; longer input is ignored, not an error.
const MAX_BOUND_DIGITS: usize = 12;

/// Sort orders a shopper may choose; anything else keeps the default order (`sort`, newest first).
///
/// AI-DLC: unit storefront · story US-LW-005
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    /// Shop order: `sort` ascending, newest first.
    #[default]
    Default,
    /// Newest first.
    IdDesc,
    /// Oldest first.
    IdAsc,
    /// Best sellers first.
    SoldDesc,
    /// Cheapest first (running promotion price, else list price; group products last).
    PriceAsc,
    /// Dearest first (group products last).
    PriceDesc,
    /// Name A–Z in the page language.
    NameAsc,
}

impl SortKey {
    /// Whether the order tells which product costs more.
    pub fn by_price(self) -> bool {
        matches!(self, Self::PriceAsc | Self::PriceDesc)
    }

    /// Every choice with its query value, in the order a sort menu lists them.
    pub const CHOICES: [SortKey; 6] = [
        Self::IdDesc,
        Self::IdAsc,
        Self::SoldDesc,
        Self::PriceAsc,
        Self::PriceDesc,
        Self::NameAsc,
    ];

    /// The choice of query value `value` (`filter_sort`); unknown or missing → [`SortKey::Default`].
    ///
    /// AI-DLC: unit storefront · story US-LW-005
    pub fn parse(value: Option<&str>) -> Self {
        Self::CHOICES
            .into_iter()
            .find(|choice| Some(choice.token()) == value)
            .unwrap_or_default()
    }

    /// Query value of the choice (empty for the default order).
    pub fn token(self) -> &'static str {
        match self {
            Self::Default => "",
            Self::IdDesc => "id_desc",
            Self::IdAsc => "id_asc",
            Self::SoldDesc => "sold_desc",
            Self::PriceAsc => "price_asc",
            Self::PriceDesc => "price_desc",
            Self::NameAsc => "name_asc",
        }
    }

    /// Column and direction of the data map's `filter_sort` (`sort`, `order`).
    pub fn sort_and_order(self) -> (&'static str, &'static str) {
        match self {
            Self::Default => ("", ""),
            Self::IdDesc => ("id", "desc"),
            Self::IdAsc => ("id", "asc"),
            Self::SoldDesc => ("sold", "desc"),
            Self::PriceAsc => ("price", "asc"),
            Self::PriceDesc => ("price", "desc"),
            Self::NameAsc => ("name", "asc"),
        }
    }
}

/// Price bounds a shopper typed, whole numbers in the display currency.
///
/// AI-DLC: unit storefront · story US-LW-005
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PriceRange {
    /// Lowest price.
    pub min: Option<u64>,
    /// Highest price.
    pub max: Option<u64>,
}

impl PriceRange {
    /// Parses `min__max` (either side may be empty); bounds that are not whole numbers are ignored, and a reversed
    /// pair is swapped. A lone `min` filters too (PHP ignored it — Logical Design §11 #9).
    ///
    /// AI-DLC: unit storefront · story US-LW-005
    pub fn parse(value: Option<&str>) -> Self {
        let Some((min, max)) = value.and_then(|value| value.split_once("__")) else {
            return Self::default();
        };
        let bound = |text: &str| {
            let text = text.trim();
            (!text.is_empty() && text.len() <= MAX_BOUND_DIGITS && text.bytes().all(|b| b.is_ascii_digit()))
                .then(|| text.parse::<u64>().ok())
                .flatten()
        };
        let (min, max) = (bound(min), bound(max).filter(|max| *max > 0));
        match (min, max) {
            (Some(low), Some(high)) if low > high => Self {
                min: Some(high),
                max: Some(low),
            },
            (min, max) => Self { min, max },
        }
    }

    /// Whether neither bound is set.
    pub fn is_empty(self) -> bool {
        self.min.is_none() && self.max.is_none()
    }

    /// The value written back to the query string (`min__max`).
    pub fn token(self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let text = |bound: Option<u64>| bound.map(|value| value.to_string()).unwrap_or_default();
        format!("{}__{}", text(self.min), text(self.max))
    }

    /// The bounds in the base currency: `round(value / rate)`, as PHP converts them.
    ///
    /// AI-DLC: unit storefront · story US-LW-005
    pub fn in_base(self, rate: &Decimal) -> (Option<Decimal>, Option<Decimal>) {
        let convert = |bound: Option<u64>| {
            bound.map(|value| match *rate > Decimal::from(0) {
                true => round_half_away(&(Decimal::from(value) / rate), 0),
                false => Decimal::from(value),
            })
        };
        (convert(self.min), convert(self.max))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allowlisted_sorts_are_kept() {
        assert_eq!(SortKey::parse(Some("price_asc")), SortKey::PriceAsc);
        assert_eq!(SortKey::parse(Some("price; DROP")), SortKey::Default);
        assert_eq!(SortKey::parse(None), SortKey::Default);
        assert!(
            SortKey::CHOICES
                .iter()
                .all(|choice| SortKey::parse(Some(choice.token())) == *choice)
        );
    }

    #[test]
    fn price_ranges_swap_and_ignore_junk() {
        assert_eq!(
            PriceRange::parse(Some("500__100")),
            PriceRange {
                min: Some(100),
                max: Some(500)
            }
        );
        assert_eq!(
            PriceRange::parse(Some("100__")),
            PriceRange {
                min: Some(100),
                max: None
            }
        );
        assert_eq!(PriceRange::parse(Some("abc__-1")), PriceRange::default());
        assert_eq!(PriceRange::parse(Some("100")), PriceRange::default());
        assert_eq!(PriceRange::parse(Some("0__0")).token(), "0__");
    }

    #[test]
    fn display_bounds_convert_back_to_the_base_currency() {
        let range = PriceRange {
            min: Some(25000),
            max: Some(50000),
        };
        let (min, max) = range.in_base(&"25000".parse().unwrap());
        assert_eq!((min, max), (Some(Decimal::from(1)), Some(Decimal::from(2))));
    }
}
