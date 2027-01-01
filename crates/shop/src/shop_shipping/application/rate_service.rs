//! Quoting (ADR-shop-shipping-rate-quote-and-snapshot): every carrier of the store at once, each under a time limit;
//! a failing carrier is left out and rests 60 s for this visit; rates are converted once and sorted by price; the
//! answer is cached for the visit and request for 600 s (never when a carrier was unavailable). The chosen rate is
//! taken back from that answer — never from the browser — and frozen into the order's snapshot. Every answer is first
//! cut to the limits of the contract, so no carrier can flood the checkout or keep an old price alive.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-checkout-rates
// @aidlc-story US-shop-shipping-rate-snapshot
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-adr ADR-shop-shipping-rate-quote-and-snapshot

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::{ActiveExtensions, ActiveSnapshot};
use laravel::db;
use laravel::numeric::Decimal;
use laravel::time::ExactDuration;
use serde::{Deserialize, Serialize};

use super::guard::guarded;
use super::providers::{ShippingProviderEntry, ShippingProviders};
use super::settings::StoreSettings;
use crate::shop_shipping::application::request::request_hash;
use crate::shop_shipping::contract::{RateError, RateRequest, RateResult};
use crate::shop_shipping::domain::rate::{
    QuoteFacts, RateSnapshot, SnapshotState, check_rate, convert, settle, snapshot_state, sort_by_price, within_limits,
};
use crate::shop_shipping::domain::tracking::log_text;
use crate::storefront::application::visit::Visit;

/// How long a quote answer is reused within a visit.
pub const QUOTE_CACHE_SECONDS: u64 = 600;
/// How long a carrier that failed rests within a visit.
pub const COOLDOWN_SECONDS: u64 = 60;
/// Code of a carrier left out of an answer.
pub const UNAVAILABLE: &str = "unavailable";
/// Code of a rate dropped because the shop does not have its currency.
pub const CURRENCY_UNKNOWN: &str = "currency_unknown";
/// Code of a rate dropped because its amount or service code breaks the contract or cannot be charged and stored.
pub const RATE_INVALID: &str = "rate_invalid";
/// Session key of the visit's quote token.
pub const QUOTE_TOKEN_KEY: &str = "shipping.quote_token";
/// Length of a quote token.
const TOKEN_LENGTH: usize = 32;

/// The visit a quote belongs to (a random token kept in the session — the session id is not exposed).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteScope(String);

impl QuoteScope {
    /// A scope named `token` (letters and digits only, at most 64).
    pub fn new(token: &str) -> Self {
        Self(token.chars().filter(char::is_ascii_alphanumeric).take(64).collect())
    }

    /// The scope of `visit`, created on first use.
    pub fn of(visit: &dyn Visit) -> Self {
        let token: Option<String> = visit.get(QUOTE_TOKEN_KEY);
        match token.filter(|t| t.len() == TOKEN_LENGTH) {
            Some(token) => Self::new(&token),
            None => {
                let token = laravel::str::random(TOKEN_LENGTH);
                visit.put(QUOTE_TOKEN_KEY, token.clone());
                Self::new(&token)
            }
        }
    }

    /// The token.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Currency the shopper sees prices in.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayCurrency {
    /// Code.
    pub code: String,
    /// Units per base unit.
    pub rate: Decimal,
    /// Decimal places shown.
    pub precision: u32,
}

/// Exchange rates of every shop currency (`code => units per base`), whatever their status (S-Cart PHP
/// `ShopCurrency::getListRate`).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub async fn exchange_rates() -> laravel::Result<BTreeMap<String, Decimal>> {
    let rows: Vec<(String, Decimal)> = db::query!("SELECT code, exchange_rate FROM gp247_shop_currency")
        .select_as()
        .await?;
    Ok(rows
        .into_iter()
        .map(|(code, rate)| (code.trim().to_ascii_uppercase(), rate))
        .collect())
}

/// The display currency `code`, else the base currency; `None` when the shop has no currency.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub async fn display_currency(code: Option<&str>) -> laravel::Result<Option<DisplayCurrency>> {
    let rows: Vec<(String, Decimal, i16, i16)> = db::query!(
        "SELECT code, exchange_rate, precision, is_base FROM gp247_shop_currency ORDER BY is_base DESC, code"
    )
    .select_as()
    .await?;
    let wanted = code.map(|c| c.trim().to_ascii_uppercase());
    let pick = rows
        .iter()
        .find(|(c, ..)| wanted.as_deref() == Some(c.trim().to_ascii_uppercase().as_str()))
        .or_else(|| rows.iter().find(|(.., is_base)| *is_base == 1))
        .or_else(|| rows.first());
    Ok(pick.map(|(c, rate, precision, _)| DisplayCurrency {
        code: c.trim().to_ascii_uppercase(),
        rate: rate.clone(),
        precision: u32::try_from(*precision).unwrap_or(2),
    }))
}

/// The answer to a request: rates cheapest first, and the soft problems per carrier.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    /// Rates.
    pub rates: Vec<RateSnapshot>,
    /// Problems per carrier.
    pub errors: BTreeMap<String, Vec<RateError>>,
}

impl Quote {
    /// The rate `chosen` is an earlier copy of. WHY not by id alone: a carrier left with one service names its rate without it.
    fn same_as(&self, chosen: &RateSnapshot) -> Option<&RateSnapshot> {
        self.rate(&chosen.rate_id).or_else(|| {
            self.rates
                .iter()
                .find(|rate| rate.plugin_key == chosen.plugin_key && rate.service_code == chosen.service_code)
        })
    }

    /// Whether carrier `key` runs but did not answer.
    fn is_silent(&self, key: &str) -> bool {
        self.errors
            .get(key)
            .is_some_and(|errors| errors.iter().any(|error| error.code == UNAVAILABLE))
    }

    /// The rate `rate_id`.
    pub fn rate(&self, rate_id: &str) -> Option<&RateSnapshot> {
        self.rates.iter().find(|r| r.rate_id == rate_id)
    }
}

/// A rate as the checkout template lists it (S-Cart PHP `$shippingPlugins` shape).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RateRow {
    /// Rate id (value of the choice).
    pub rate_id: String,
    /// Title.
    pub title: String,
    /// Display amount.
    pub value: Decimal,
    /// Display currency.
    pub currency: String,
    /// Expected delivery, `min–max` days (empty when unknown).
    pub eta: String,
    /// Service code.
    pub service_code: String,
    /// Provider id.
    pub plugin: String,
}

/// Rows of `quote` for the checkout template.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
pub fn view_rows(quote: &Quote) -> Vec<RateRow> {
    quote
        .rates
        .iter()
        .map(|r| RateRow {
            rate_id: r.rate_id.clone(),
            title: r.title.clone(),
            value: r.display_amount.clone(),
            currency: r.display_currency.clone(),
            eta: match (r.eta_min_days, r.eta_max_days) {
                (Some(min), Some(max)) if min != max => format!("{min}–{max}"),
                (Some(days), _) | (None, Some(days)) => days.to_string(),
                (None, None) => String::new(),
            },
            service_code: r.service_code.clone(),
            plugin: r.plugin_key.clone(),
        })
        .collect()
}

/// Unix second now.
fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

/// Cache key of the answer to `hash` in `display` for the visit.
fn quote_key(scope: &QuoteScope, display: &str, hash: &str) -> String {
    format!("gp247:shipping:quotes:{}:{display}:{hash}", scope.as_str())
}

/// Cache key of the rest of `provider` for the visit.
fn cooldown_key(scope: &QuoteScope, provider: &str) -> String {
    format!("gp247:shipping:down:{}:{provider}", scope.as_str())
}

/// Quotes `request` with the extensions running now.
///
/// # Errors
///
/// Database, cache or container failures (carrier failures never are).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
pub async fn quote(scope: &QuoteScope, request: &RateRequest, display: &DisplayCurrency) -> laravel::Result<Quote> {
    let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
    quote_with(scope, request, display, snapshot, true).await
}

/// Same as [`quote`] with a given extension snapshot; `use_cache = false` asks every carrier again (the answer is
/// still cached).
///
/// # Errors
///
/// As [`quote`].
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
pub async fn quote_with(
    scope: &QuoteScope,
    request: &RateRequest,
    display: &DisplayCurrency,
    snapshot: Arc<ActiveSnapshot>,
    use_cache: bool,
) -> laravel::Result<Quote> {
    let store = StoreId::parse(&request.store_id).unwrap_or_else(|_| StoreId::root());
    if !StoreSettings::load(&store).await?.use_shipping() {
        return Ok(Quote::default());
    }
    let hash = request_hash(request);
    let key = quote_key(scope, &display.code, &hash);
    if use_cache && let Some(cached) = laravel::cache::get::<Quote>(&key).await? {
        return Ok(cached);
    }
    let providers = laravel::resolve::<ShippingProviders>().await?;
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_provider_timeout_ms;
    let mut answers = Vec::new();
    let mut quote = Quote::default();
    for entry in providers.running(&store, &snapshot) {
        if laravel::cache::has(&cooldown_key(scope, &entry.id)).await? {
            quote.errors.insert(entry.id.clone(), vec![unavailable()]);
            continue;
        }
        answers.push((
            entry.clone(),
            laravel::task::spawn(call_rates(entry, request.clone(), limit)),
        ));
    }
    let rates = exchange_rates().await?;
    let mut skipped = !quote.errors.is_empty();
    for (entry, handle) in answers {
        let answer = handle
            .await
            .unwrap_or_else(|_| Err(crate::shop_shipping::contract::ProviderError::new(UNAVAILABLE, "")));
        match answer {
            Ok(result) => {
                let facts = (entry.id.as_str(), hash.as_str(), request.total_weight_grams());
                add_rates(&mut quote, &entry, result, &rates, display, facts);
            }
            Err(error) => {
                providers.report(&entry.id, "rates", &error);
                skipped = true;
                quote.errors.insert(entry.id.clone(), vec![unavailable()]);
                let rest = ExactDuration::from(Duration::from_secs(COOLDOWN_SECONDS));
                laravel::cache::put(&cooldown_key(scope, &entry.id), true, rest).await?;
            }
        }
    }
    sort_by_price(&mut quote.rates);
    if !skipped {
        let ttl = ExactDuration::from(Duration::from_secs(QUOTE_CACHE_SECONDS));
        laravel::cache::put(&key, &quote, ttl).await?;
    }
    Ok(quote)
}

/// The error of a carrier left out of an answer.
fn unavailable() -> RateError {
    RateError {
        code: UNAVAILABLE.to_string(),
        message: String::new(),
    }
}

/// Asks `entry` for rates under the time limit.
async fn call_rates(
    entry: ShippingProviderEntry,
    request: RateRequest,
    limit_ms: u64,
) -> Result<RateResult, crate::shop_shipping::contract::ProviderError> {
    let provider = Arc::clone(&entry.provider);
    guarded(limit_ms, async move { provider.rates(&request).await }).await
}

/// Adds the converted rates of one carrier to `quote` (a repeated rate id replaces the earlier one in place).
fn add_rates(
    quote: &mut Quote,
    entry: &ShippingProviderEntry,
    result: RateResult,
    rates: &BTreeMap<String, Decimal>,
    display: &DisplayCurrency,
    (plugin_key, hash, weight): (&str, &str, u64),
) {
    let kept = within_limits(&result);
    if kept != result {
        tracing::warn!(provider = %entry.id, rates = result.rates.len(), errors = result.errors.len(), "shipping answer outside the limits of the contract; shortened");
    }
    let mut errors = kept.errors;
    // WHY the number sent: rate ids stay the same whatever the limits leave out.
    let multi = result.rates.len() > 1;
    for rate in &kept.rates {
        let Some(converted) = convert(
            &rate.amount,
            rates.get(&rate.amount.currency),
            &display.rate,
            display.precision,
        ) else {
            let currency = log_text(&rate.amount.currency);
            tracing::warn!(provider = %entry.id, currency = currency.as_str(), "shipping rate in a currency the shop does not have; dropped");
            errors.push(RateError {
                code: CURRENCY_UNKNOWN.to_string(),
                message: String::new(),
            });
            continue;
        };
        if let Err(problem) = check_rate(rate, &converted) {
            tracing::warn!(provider = %entry.id, ?problem, "shipping rate the shop cannot charge or store; dropped");
            errors.push(RateError {
                code: RATE_INVALID.to_string(),
                message: String::new(),
            });
            continue;
        }
        let snapshot = RateSnapshot::build(
            rate,
            converted,
            QuoteFacts {
                plugin_key,
                multi,
                display_currency: &display.code,
                request_hash: hash,
                weight_grams: weight,
                now: now(),
            },
        );
        match quote.rates.iter_mut().find(|r| r.rate_id == snapshot.rate_id) {
            Some(existing) => *existing = snapshot,
            None => quote.rates.push(snapshot),
        }
    }
    if !errors.is_empty() {
        quote.errors.insert(entry.id.clone(), errors);
    }
}

/// The rate `rate_id` for `request`, taken from the visit's answer (`fresh` asks the carriers again).
///
/// # Errors
///
/// As [`quote`].
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub async fn find(
    scope: &QuoteScope,
    request: &RateRequest,
    display: &DisplayCurrency,
    rate_id: &str,
    fresh: bool,
) -> laravel::Result<Option<RateSnapshot>> {
    let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
    let answer = quote_with(scope, request, display, snapshot, !fresh).await?;
    Ok(answer.rate(rate_id).cloned())
}

/// The rate an order about to be placed charges (S-Cart PHP `ShippingCheckout::resolveForTotals`): the chosen
/// snapshot while it matches `committed` and has not expired; otherwise quoted again — a changed cart or address
/// through the visit cache, an expired one fresh. `None` means the order must be refused (never shipped for free).
///
/// # Errors
///
/// As [`quote`].
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub async fn resolve_for_order(
    scope: &QuoteScope,
    chosen: RateSnapshot,
    committed: &RateRequest,
    display: &DisplayCurrency,
) -> laravel::Result<Option<RateSnapshot>> {
    let extensions = laravel::resolve::<ActiveExtensions>().await?.current().await;
    resolve_with(scope, chosen, committed, display, extensions).await
}

/// Same as [`resolve_for_order`] with a given extension snapshot.
///
/// # Errors
///
/// As [`quote`].
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
pub async fn resolve_with(
    scope: &QuoteScope,
    chosen: RateSnapshot,
    committed: &RateRequest,
    display: &DisplayCurrency,
    extensions: Arc<ActiveSnapshot>,
) -> laravel::Result<Option<RateSnapshot>> {
    let state = snapshot_state(&chosen, Some(&request_hash(committed)), now());
    if state == SnapshotState::Valid {
        return Ok(Some(chosen));
    }
    let ask = async |cached: bool| quote_with(scope, committed, display, extensions.clone(), cached).await;
    let mut answer = ask(state != SnapshotState::Expired).await?;
    if answer.same_as(&chosen).is_some_and(|rate| rate.is_expired(now())) {
        // WHY: the visit cache may hold a rate the carrier already expired; never charge it.
        answer = ask(false).await?;
    }
    let fresh = answer.same_as(&chosen).cloned();
    let silent = answer.is_silent(&chosen.plugin_key);
    Ok(settle(state, chosen, fresh, silent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_keep_letters_and_digits_only() {
        assert_eq!(QuoteScope::new("ab:c/1*").as_str(), "abc1");
        assert_eq!(QuoteScope::new(&"x".repeat(80)).as_str().len(), 64);
    }
}
