//! Default currencies of a fresh install (USD base, VND, JPY — same data as S-Cart PHP), embedded in the binary.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-jpy-default-currency
// @aidlc-story US-CMP-base-currency-explicit
// @aidlc-adr ADR-compat-foundation-money-decimal-base-currency
// @aidlc-story US-CLI-005
// @aidlc-adr ADR-system-cli-command-output-envelope

use gp247_core::kernel::{Currency, CurrencyCode, DomainError, ExchangeRate, ensure_single_base};
use gp247_core::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::db;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Default currency rows, in display order.
const DEFAULT_CURRENCIES: &str = include_str!("../../../resources/seed/currencies.json");

/// One default currency row as stored in `gp247_shop_currency`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrencySeed {
    /// ISO code.
    pub code: String,
    /// Display name.
    pub name: String,
    /// Symbol shown with amounts.
    pub symbol: String,
    /// Rate from the base currency, as a decimal string (`numeric(16,6)`).
    pub exchange_rate: String,
    /// Decimals shown.
    pub precision: u8,
    /// 1 when the symbol is written before the amount.
    pub symbol_first: i16,
    /// Thousands separator.
    pub thousands: String,
    /// 1 when offered to customers.
    pub status: i16,
    /// 1 for the base currency.
    pub is_base: i16,
    /// Display order.
    pub sort: i32,
}

impl CurrencySeed {
    /// The row as a kernel [`Currency`], so the money invariants apply to the seed too.
    ///
    /// Errors: [`DomainError::InvalidValue`] when the code or rate is invalid.
    fn to_currency(&self) -> Result<Currency, DomainError> {
        Ok(Currency {
            code: CurrencyCode::parse(&self.code)?,
            name: self.name.clone(),
            symbol: self.symbol.clone(),
            precision: self.precision,
            symbol_first: self.symbol_first == 1,
            thousands: self.thousands.clone(),
            exchange_rate: ExchangeRate::parse(&self.exchange_rate)?,
            is_base: self.is_base == 1,
        })
    }
}

/// The embedded default currencies, checked against the money invariants (valid rows, exactly one base).
///
/// Errors: [`DomainError`] when the embedded data breaks an invariant.
///
/// AI-DLC: unit compat-foundation · story US-CMP-base-currency-explicit
pub fn default_currencies() -> Result<Vec<CurrencySeed>, DomainError> {
    let seeds: Vec<CurrencySeed> = serde_json::from_str(DEFAULT_CURRENCIES)
        .map_err(|_| DomainError::invalid("currencies", "embedded seed is not valid JSON"))?;
    let currencies = seeds
        .iter()
        .map(CurrencySeed::to_currency)
        .collect::<Result<Vec<_>, _>>()?;
    for currency in &currencies {
        currency.validate()?;
    }
    ensure_single_base(&currencies)?;
    Ok(seeds)
}

/// Inserts the default currencies when the site has none; returns the number of rows added.
///
/// A site that already has currencies is left untouched (rates, status and base stay as the owner set them).
///
/// Errors: invalid embedded seed or database errors.
///
/// AI-DLC: unit compat-foundation · story US-CMP-jpy-default-currency
pub async fn seed_currencies() -> laravel::Result<u64> {
    let payload = serde_json::to_string(&default_currencies()?)?;
    let added = db::query!(
        "INSERT INTO gp247_shop_currency (code, name, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         SELECT code, name, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort
         FROM jsonb_to_recordset(CAST({payload} AS jsonb))
              AS x(code varchar, name varchar, symbol varchar, exchange_rate numeric, precision smallint,
                   symbol_first smallint, thousands varchar, status smallint, is_base smallint, sort integer)
         WHERE NOT EXISTS (SELECT 1 FROM gp247_shop_currency)
         ORDER BY sort"
    )
    .update()
    .await?;
    Ok(added)
}

/// Add the default currencies (USD base, VND, JPY) when the site has none.
#[command("gp247:seed-currencies")]
pub async fn seed_currencies_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-currencies", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it inserts only into an empty table, never updates or
        // deletes, and a fresh production install needs it.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let added = seed_currencies().await?;
        Ok(report.success(console, json!({ "added": added }), |console| {
            console.info(format!("Added {added} currency(ies)."));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_set_has_usd_as_the_only_base_and_jpy_without_decimals() {
        let seeds = default_currencies().unwrap();
        let codes: Vec<&str> = seeds.iter().map(|s| s.code.as_str()).collect();
        assert_eq!(codes, ["USD", "VND", "JPY"]);
        let base: Vec<&str> = seeds
            .iter()
            .filter(|s| s.is_base == 1)
            .map(|s| s.code.as_str())
            .collect();
        assert_eq!(base, ["USD"]);
        let jpy = seeds.iter().find(|s| s.code == "JPY").unwrap();
        assert_eq!(
            (
                jpy.exchange_rate.as_str(),
                jpy.precision,
                jpy.symbol_first,
                jpy.status,
                jpy.sort
            ),
            ("150.000000", 0, 1, 1, 2)
        );
    }
}
