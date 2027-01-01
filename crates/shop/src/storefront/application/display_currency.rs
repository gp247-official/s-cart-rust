//! The currency prices are shown in: the shopper's choice kept in the session when it is active, else the store's
//! default, else the base currency (US-storefront-currency-display-precision).
// @aidlc-unit storefront
// @aidlc-story US-storefront-currency-display-precision
// @aidlc-adr ADR-storefront-screen-context-contributors

use std::time::Duration;

use gp247_core::compat_foundation::application::content_cache;
use gp247_core::kernel::{Currency, CurrencyCode, ExchangeRate, round_half_away};
use gp247_front::frontend_template_dev::domain::common_context::CurrencyItem;
use gp247_front::storefront::application::contributors::DisplayCurrencyChoice;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::Session;
use serde::{Deserialize, Serialize};

/// Session key of the chosen currency (as in PHP).
pub const CURRENCY_SESSION_KEY: &str = "currency";
/// Cache version group of currencies; the currency admin moves it after a write.
pub const CURRENCY_GROUP: &str = "shop.currency";
/// Longest a cached list lives when no write moved its group.
const CURRENCY_TTL: Duration = Duration::from_secs(300);

/// An active currency row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, db::FromRow)]
struct CurrencyRow {
    code: String,
    name: String,
    symbol: String,
    exchange_rate: String,
    precision: i16,
    symbol_first: bool,
    thousands: String,
    is_base: bool,
}

impl CurrencyRow {
    /// The kernel currency; a row with a bad code or rate is skipped.
    fn currency(&self) -> Option<Currency> {
        Some(Currency {
            code: CurrencyCode::parse(&self.code).ok()?,
            name: self.name.clone(),
            symbol: self.symbol.clone(),
            precision: u8::try_from(self.precision).ok()?,
            symbol_first: self.symbol_first,
            thousands: self.thousands.clone(),
            exchange_rate: ExchangeRate::parse(&self.exchange_rate).ok()?,
            is_base: self.is_base,
        })
    }
}

/// Active currencies, by sort.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub async fn active_currencies() -> laravel::Result<Vec<Currency>> {
    let rows: Vec<CurrencyRow> = content_cache::remember(
        &[CURRENCY_GROUP],
        "gp247:storefront:currencies",
        CURRENCY_TTL,
        async || {
            db::query!(
                "SELECT code, name, symbol, exchange_rate::text AS exchange_rate, precision,
                    COALESCE(symbol_first, 0) = 1 AS symbol_first, COALESCE(thousands, ',') AS thousands,
                    COALESCE(is_base, 0) = 1 AS is_base
             FROM gp247_shop_currency WHERE status = 1 ORDER BY sort, code"
            )
            .select_as::<CurrencyRow>()
            .await
        },
    )
    .await?;
    Ok(rows.iter().filter_map(CurrencyRow::currency).collect())
}

/// Currencies switched off: an order placed in one still shows its money in it.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-SADM-order-currency-display
pub async fn inactive_currencies() -> laravel::Result<Vec<Currency>> {
    let rows = db::query!(
        "SELECT code, name, symbol, exchange_rate::text AS exchange_rate, precision,
                COALESCE(symbol_first, 0) = 1 AS symbol_first, COALESCE(thousands, ',') AS thousands,
                COALESCE(is_base, 0) = 1 AS is_base
         FROM gp247_shop_currency WHERE COALESCE(status, 0) <> 1 ORDER BY code"
    )
    .select_as::<CurrencyRow>()
    .await?;
    Ok(rows.iter().filter_map(CurrencyRow::currency).collect())
}

/// The display currency: the session's choice, else `store_default`, else the base currency, else the first one.
/// `None` when no currency is active.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub fn choose(currencies: &[Currency], chosen: Option<&str>, store_default: &str) -> Option<Currency> {
    let find = |code: &str| {
        currencies
            .iter()
            .find(|currency| currency.code.as_str() == code)
            .cloned()
    };
    chosen
        .and_then(find)
        .or_else(|| find(store_default))
        .or_else(|| currencies.iter().find(|currency| currency.is_base).cloned())
        .or_else(|| currencies.first().cloned())
}

/// The data map entries of the display currency and the switcher.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub fn choice(currencies: &[Currency], current: Currency, url: impl Fn(&str) -> String) -> DisplayCurrencyChoice {
    let item = |currency: &Currency| CurrencyItem {
        code: currency.code.as_str().to_string(),
        name: currency.name.clone(),
        symbol: currency.symbol.clone(),
        url: url(currency.code.as_str()),
    };
    DisplayCurrencyChoice {
        item: CurrencyItem {
            url: String::new(),
            ..item(&current)
        },
        choices: currencies.iter().map(item).collect(),
        currency: current,
    }
}

/// Reads the session choice and picks the display currency of the request.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub async fn display_currency(
    session: &Session,
    store_default: &str,
) -> laravel::Result<Option<(Currency, Vec<Currency>)>> {
    let currencies = active_currencies().await?;
    let chosen: Option<String> = session.get(CURRENCY_SESSION_KEY);
    Ok(choose(&currencies, chosen.as_deref(), store_default).map(|current| (current, currencies)))
}

/// A currency to format with when the shop has no active currency (amounts as stored, two decimals).
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub fn fallback_currency(code: &str) -> Currency {
    Currency {
        code: CurrencyCode::parse(code)
            .or_else(|_| CurrencyCode::parse("USD"))
            .expect("USD is a valid code"),
        name: code.to_string(),
        symbol: String::new(),
        precision: 2,
        symbol_first: false,
        thousands: ",".into(),
        exchange_rate: ExchangeRate::one(),
        is_base: true,
    }
}

/// A base amount in `currency`, rounded to its precision, as the decimal text the data map carries.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
pub fn shown(currency: &Currency, base: &Decimal) -> String {
    round_half_away(&currency.convert(base), u32::from(currency.precision)).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn currency(code: &str, rate: &str, precision: u8, base: bool) -> Currency {
        Currency {
            code: CurrencyCode::parse(code).unwrap(),
            name: code.into(),
            symbol: code.into(),
            precision,
            symbol_first: false,
            thousands: ",".into(),
            exchange_rate: ExchangeRate::parse(rate).unwrap(),
            is_base: base,
        }
    }

    #[test]
    fn the_choice_falls_back_to_the_store_then_the_base_currency() {
        let all = [currency("USD", "1", 2, true), currency("VND", "25000", 0, false)];
        assert_eq!(
            choose(&all, Some("VND"), "USD").map(|c| c.code),
            Some(CurrencyCode::parse("VND").unwrap())
        );
        assert_eq!(
            choose(&all, Some("EUR"), "VND").map(|c| c.code),
            Some(CurrencyCode::parse("VND").unwrap())
        );
        assert_eq!(
            choose(&all, None, "EUR").map(|c| c.code),
            Some(CurrencyCode::parse("USD").unwrap())
        );
        assert!(choose(&[], None, "USD").is_none());
    }

    #[test]
    fn amounts_are_shown_with_the_precision_of_the_currency() {
        let vnd = currency("VND", "25000", 0, false);
        assert_eq!(shown(&vnd, &"12.34".parse().unwrap()), "308500");
        let usd = currency("USD", "1", 2, true);
        assert_eq!(shown(&usd, &"10".parse().unwrap()), "10.00");
    }
}
