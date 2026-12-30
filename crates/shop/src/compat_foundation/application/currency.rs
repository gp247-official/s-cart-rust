//! The base currency of the shop, read from one place (NFR-MAINT-base-currency-single-source): the currency
//! flagged `is_base`, never guessed from an exchange rate of 1.
// @aidlc-unit compat-foundation
// @aidlc-story US-SADM-money-input-currency-hint
// @aidlc-adr ADR-compat-foundation-money-decimal-base-currency

use laravel::db;

/// Code of the base currency, or `None` before any currency is installed.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-SADM-money-input-currency-hint
pub async fn base_currency_code() -> laravel::Result<Option<String>> {
    db::query!("SELECT code FROM gp247_shop_currency WHERE is_base = 1 ORDER BY code LIMIT 1")
        .select_as::<String>()
        .await
        .map(|codes| codes.into_iter().next())
}
