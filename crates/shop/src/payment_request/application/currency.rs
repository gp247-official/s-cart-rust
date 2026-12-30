//! The shop's currencies for payment requests (S-Cart PHP seam `gp247-config.payment.currencies` + `currency_labels`,
//! read directly here since the Unit lives in the shop crate).
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-story US-payment-request-admin-screen
// @aidlc-adr ADR-payment-request-module-and-money

use laravel::db;
use serde::Serialize;

use crate::compat_foundation::application::currency::base_currency_code;
use crate::payment_request::domain::currency::CurrencyCatalog;

/// One active currency of the shop.
#[derive(Debug, Clone, PartialEq, Eq, db::FromRow)]
struct CurrencyRow {
    code: String,
    name: String,
    precision: i16,
}

/// A choice of the currency select.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CurrencyChoice {
    /// Code.
    pub value: String,
    /// `CODE — Name`.
    pub label: String,
}

/// Active currencies, by code.
async fn rows() -> laravel::Result<Vec<CurrencyRow>> {
    db::query!("SELECT code, name, precision FROM gp247_shop_currency WHERE status = 1 ORDER BY code")
        .select_as::<CurrencyRow>()
        .await
}

/// The currencies requests may use (empty catalog when the shop lists none).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub async fn catalog() -> laravel::Result<CurrencyCatalog> {
    let rows = rows().await?;
    Ok(CurrencyCatalog::new(
        rows.into_iter()
            .map(|row| (row.code, u32::try_from(row.precision).unwrap_or(0))),
    ))
}

/// Choices of the currency select (`None`: no list, the form shows a three-letter field) and the default code.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn choices() -> laravel::Result<(Option<Vec<CurrencyChoice>>, Option<String>)> {
    // WHY: currencies with more decimals than the columns keep cannot be used by requests (`CurrencyCatalog::accepts`).
    let rows: Vec<CurrencyRow> = rows().await?.into_iter().filter(|r| r.precision <= 2).collect();
    let base = base_currency_code().await?;
    if rows.is_empty() {
        return Ok((None, base));
    }
    let list = rows
        .into_iter()
        .map(|row| CurrencyChoice {
            label: if row.name.trim().is_empty() {
                row.code.clone()
            } else {
                format!("{} — {}", row.code, row.name.trim())
            },
            value: row.code,
        })
        .collect();
    Ok((Some(list), base))
}
