//! The checkout of one store: the cart priced now, the answers given so far, what is still to answer, the deliveries and
//! payment methods offered, and the quote every page shows (ADR-storefront-checkout-draft-and-steps). A browser only
//! sends names of choices; each is looked up in the list the server has just built.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-payment-note
// @aidlc-story US-LW-checkout-city-district
// @aidlc-story US-LW-checkout-total-freshness
// @aidlc-adr ADR-storefront-checkout-draft-and-steps
// @aidlc-adr ADR-storefront-checkout-quote-money
// @aidlc-adr ADR-storefront-checkout-payment-methods

pub mod draft;
pub mod place;

use std::collections::BTreeMap;

use gp247_core::compat_foundation::application::keyed_mac::{keyed_mac, keyed_mac_matches};
use gp247_core::kernel::{Currency, Locale, StoreId};
use laravel::numeric::Decimal;
use serde_json::json;

use self::draft::{Draft, current, keep, lines_mark};
use super::cart;
use super::catalog_read::CatalogUrls;
use super::customer_auth::account::CustomerAccount;
use super::priced_cart::{BlockedLine, PricedCart, names_of, price_cart};
use super::settings::{StorefrontSettings, storefront_settings};
use super::visit::Visit;
use crate::payment_request::application::gateways::CheckoutMethod;
use crate::payment_request::application::service::PaymentContext;
use crate::payment_request::contract::CheckoutFacts;
use crate::shop_address::domain::field::Context;
use crate::shop_address::domain::resolution::AddressInput;
use crate::shop_admin::application::customer::{checked_address, field_set_for};
use crate::shop_admin::application::order::settings::OrderSettings;
use crate::shop_admin::domain::customer_fields::{CustomerFieldSet, CustomerInput, FieldState, review};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};
use crate::shop_shipping::application::items::ProductLine;
use crate::shop_shipping::application::rate_request::from_checkout;
use crate::shop_shipping::application::rate_service::{self, DisplayCurrency, QuoteScope};
use crate::shop_shipping::contract::{Money, RateRequest};
use crate::shop_shipping::domain::rate::RateSnapshot;
use crate::storefront::domain::checkout::{Answers, Needs, Step, allowed};
use crate::storefront::domain::quote::Quote;

/// Longest comment an order keeps.
pub const COMMENT_MAX: usize = 300;
/// Longest id of an address.
const ADDRESS_ID_MAX: usize = 36;
/// Purpose of the mark of a quote.
const QUOTE: &str = "checkout-quote";

/// Where a checkout happens.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone)]
pub struct Place {
    /// Store.
    pub store: StoreId,
    /// Language of the page.
    pub locale: Locale,
    /// Currency the shopper pays in.
    pub currency: Currency,
}

/// The checkout of a store.
///
/// AI-DLC: unit storefront · story US-LW-006
pub struct Checkout {
    /// Where it happens.
    pub at: Place,
    /// Sale rules of the storefront.
    pub settings: StorefrontSettings,
    /// Order rules.
    pub orders: OrderSettings,
    /// The goods, priced now.
    pub goods: PricedCart,
    /// Lines that cannot be ordered, each with its reason.
    pub blocked: Vec<BlockedLine>,
    /// The answers.
    pub draft: Draft,
    /// Who orders (`None`: a guest).
    pub customer: Option<CustomerAccount>,
}

/// The fields a checkout asks about the person: those of the store's customer settings that an order keeps.
fn person_fields(set: CustomerFieldSet) -> CustomerFieldSet {
    let hidden = FieldState::default();
    CustomerFieldSet {
        birthday: hidden,
        sex: hidden,
        ..set.for_shopper(false)
    }
}

/// The fields about the person the checkout of `store` asks for.
///
/// # Errors
///
/// Configuration failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn checkout_fields(store: &StoreId) -> laravel::Result<CustomerFieldSet> {
    Ok(person_fields(field_set_for(store).await?))
}

/// What the shopper typed at the address step.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Clone, Default)]
pub struct AddressAnswer {
    /// Name and contact.
    pub person: CustomerInput,
    /// Address block, with the codes picked from lists.
    pub address: AddressInput,
    /// Comment.
    pub comment: String,
    /// Address of the book it was filled from.
    pub from: Option<String>,
    /// Keep it in the book.
    pub save: bool,
}

impl std::fmt::Debug for AddressAnswer {
    /// Prints nothing: it is personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("AddressAnswer").finish_non_exhaustive()
    }
}

/// Why a choice was not taken: the translation key to show.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotOffered(pub &'static str);

/// The deliveries offered.
///
/// AI-DLC: unit storefront · story US-LW-006
pub type Rates = Vec<RateSnapshot>;

impl Checkout {
    /// Opens the checkout of `at.store` for the cart of `visit`; `None` when that store has nothing in the cart.
    ///
    /// # Errors
    ///
    /// Database, configuration or session failures.
    ///
    /// AI-DLC: unit storefront · story US-LW-006
    pub async fn open(
        visit: &dyn Visit,
        at: Place,
        customer: Option<CustomerAccount>,
        urls: &dyn CatalogUrls,
    ) -> laravel::Result<Option<Self>> {
        let cart = cart::load(visit);
        if !cart.lines.values().any(|line| line.store_id == at.store.as_str()) {
            return Ok(None);
        }
        let settings = storefront_settings(&at.store).await?;
        let goods = price_cart(&cart, &at.store, &at.locale, &at.currency, &settings, urls).await?;
        let mut blocked = names_of(&cart, &goods.gone, &at.locale).await?;
        blocked.extend(goods.blocked(&settings, &at.currency));
        let mark = lines_mark(&cart, &at.store)?;
        let draft = current(visit, &at.store, &mark, at.currency.code.as_str());
        Ok(Some(Self {
            orders: OrderSettings::load(&at.store).await?,
            at,
            settings,
            goods,
            blocked,
            draft,
            customer,
        }))
    }

    /// What this order needs answered.
    pub fn needs(&self) -> Needs {
        Needs {
            shipping: self.orders.needs_shipping_method() && self.goods.needs_shipping(),
            payment: self.orders.needs_payment_method(),
        }
    }

    /// What is answered so far.
    pub fn answers(&self) -> Answers {
        Answers {
            address: self.draft.has_address(),
            shipping: self.draft.rate.is_some(),
            payment: self.draft.payment.is_some(),
        }
    }

    /// The step to show when `wanted` is asked for.
    ///
    /// AI-DLC: unit storefront · story US-LW-006
    pub fn step(&self, wanted: Step) -> Step {
        allowed(wanted, self.needs(), self.answers())
    }

    /// Keeps the answers in `visit`.
    pub fn keep(&self, visit: &dyn Visit) {
        keep(visit, &self.at.store, &self.draft);
    }

    /// The delivery charged: the chosen one, when something is delivered.
    pub fn rate(&self) -> Option<&RateSnapshot> {
        self.draft.rate.as_ref().filter(|_| self.needs().shipping)
    }

    /// What the order costs with the answers given so far.
    ///
    /// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
    pub fn quote(&self) -> Quote {
        let fee = self
            .rate()
            .map_or_else(|| Decimal::from(0), |rate| rate.display_amount.clone());
        self.goods.quote(&self.at.currency, &fee)
    }

    /// Mark of everything the confirmation page shows: the goods and their prices, the taxes, the delivery, the total,
    /// the currency, the way to pay, who orders, where it goes and the comment. The page sends it back, so an order is made for exactly what was on it.
    ///
    /// # Errors
    ///
    /// No valid `APP_KEY`.
    ///
    /// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
    pub fn quote_mark(&self) -> laravel::Result<String> {
        let parts = self.quote_parts();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        keyed_mac(QUOTE, &parts)
    }

    /// Whether `mark` was made for what the order costs now.
    ///
    /// # Errors
    ///
    /// No valid `APP_KEY`.
    ///
    /// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
    pub fn quote_matches(&self, mark: &str) -> laravel::Result<bool> {
        let parts = self.quote_parts();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        keyed_mac_matches(QUOTE, &parts, mark)
    }

    fn quote_parts(&self) -> Vec<String> {
        let quote = self.quote();
        let mut parts = vec![
            self.draft.token.clone(),
            self.at.currency.code.as_str().to_string(),
            quote.subtotal.to_string(),
            quote.tax.to_string(),
            quote.shipping.to_string(),
            quote.total.to_string(),
            self.rate().map(|rate| rate.rate_id.clone()).unwrap_or_default(),
            self.draft.payment.clone().unwrap_or_default(),
            // WHY as JSON: a missing field and a blank one, or two fields sharing a text, must not read the same.
            json!([self.draft.header, self.draft.comment]).to_string(),
        ];
        for (line, figures) in self.goods.lines.iter().zip(&quote.lines) {
            parts.push(format!("{}*{}@{}", line.key, line.line.qty.normalized(), figures.price));
        }
        parts
    }

    /// Takes the address typed. Another address asks for the delivery again.
    ///
    /// # Errors
    ///
    /// Outer: database failures. Inner: every refused field.
    ///
    /// AI-DLC: unit storefront · story US-LW-checkout-city-district
    pub async fn answer_address(&mut self, answer: &AddressAnswer) -> laravel::Result<Result<(), Vec<CatalogProblem>>> {
        let mut problems = Vec::new();
        let set = checkout_fields(&self.at.store).await?;
        let person = review(&set, &answer.person)
            .map_err(|found| problems.extend(found))
            .ok();
        let address = checked_address(
            &self.at.store,
            &self.at.locale,
            Context::Checkout,
            &answer.address,
            None,
        )
        .await?
        .map_err(|found| problems.extend(found))
        .ok();
        let comment = answer.comment.trim();
        if comment.chars().count() > COMMENT_MAX {
            problems.push(CatalogProblem::new(
                "comment",
                CatalogRule::TooLong { max: COMMENT_MAX },
            ));
        }
        let (Some(person), Some(address), true) = (person, address, problems.is_empty()) else {
            return Ok(Err(problems));
        };
        let mut header: BTreeMap<String, Option<String>> = BTreeMap::from([
            ("first_name".to_string(), Some(person.first_name)),
            ("last_name".to_string(), person.last_name.flatten()),
            ("first_name_kana".to_string(), person.first_name_kana.flatten()),
            ("last_name_kana".to_string(), person.last_name_kana.flatten()),
            ("email".to_string(), person.email.flatten()),
            ("phone".to_string(), person.phone.flatten()),
            ("company".to_string(), person.company.flatten()),
        ]);
        header.extend(address);
        if header != self.draft.header {
            self.draft.rate = None;
        }
        self.draft.header = header;
        self.draft.comment = comment.to_string();
        // WHY bounded: it only marks an address of the customer's own book on the form, and stays in the session.
        self.draft.address_from = answer
            .from
            .clone()
            .filter(|id| self.customer.is_some() && id.len() <= ADDRESS_ID_MAX);
        self.draft.save_address = answer.save;
        Ok(Ok(()))
    }

    /// What carriers are asked about.
    async fn rate_request(&self) -> laravel::Result<RateRequest> {
        let base = crate::compat_foundation::application::currency::base_currency_code()
            .await?
            .unwrap_or_default();
        let lines: Vec<ProductLine> = self
            .goods
            .lines
            .iter()
            .map(|priced| ProductLine {
                product_id: priced.line.product_id.clone(),
                qty: priced.line.qty.clone(),
                options: String::new(),
                unit_value: Money::new(priced.base_price.clone(), &base),
                name: priced.card.name.clone(),
            })
            .collect();
        from_checkout(
            &self.at.store,
            &self.draft.address_block(),
            &lines,
            self.draft.payment.as_deref().unwrap_or_default(),
            self.at.locale.as_str(),
        )
        .await
    }

    /// The currency fees are asked in.
    fn fee_currency(&self) -> DisplayCurrency {
        DisplayCurrency {
            code: self.at.currency.code.as_str().to_string(),
            rate: self.at.currency.exchange_rate.value().clone(),
            precision: u32::from(self.at.currency.precision),
        }
    }

    /// The deliveries offered to this address, cheapest first.
    ///
    /// # Errors
    ///
    /// Database, cache or container failures (a carrier that fails is left out).
    ///
    /// AI-DLC: unit storefront · story US-LW-006
    pub async fn rates(&self, visit: &dyn Visit) -> laravel::Result<Rates> {
        Ok(self.offers(visit).await?.rates)
    }

    /// The answer of every carrier for this address: the deliveries offered, cheapest first, and who offered none and why.
    ///
    /// # Errors
    ///
    /// Database, cache or container failures (a carrier that fails is named in the answer).
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-checkout-shipping-methods
    pub async fn offers(&self, visit: &dyn Visit) -> laravel::Result<rate_service::Quote> {
        let scope = QuoteScope::of(visit);
        let request = self.rate_request().await?;
        rate_service::quote(&scope, &request, &self.fee_currency()).await
    }

    /// Takes the delivery named `rate_id`, when it is offered.
    ///
    /// # Errors
    ///
    /// Outer: as [`Self::rates`]. Inner: it is not offered — never a delivery for free.
    ///
    /// AI-DLC: unit storefront · story US-LW-006
    pub async fn answer_shipping(
        &mut self,
        visit: &dyn Visit,
        rate_id: &str,
    ) -> laravel::Result<Result<(), NotOffered>> {
        match self
            .rates(visit)
            .await?
            .into_iter()
            .find(|rate| rate.rate_id == rate_id)
        {
            Some(rate) => {
                self.draft.rate = Some(rate);
                Ok(Ok(()))
            }
            None => Ok(Err(NotOffered("cart.validation.shippingMethod_required"))),
        }
    }

    /// The chosen delivery as it costs now; `None` when the carrier no longer offers it.
    ///
    /// # Errors
    ///
    /// As [`Self::rates`].
    ///
    /// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
    pub async fn settled_rate(&self, visit: &dyn Visit, chosen: RateSnapshot) -> laravel::Result<Option<RateSnapshot>> {
        let scope = QuoteScope::of(visit);
        let request = self.rate_request().await?;
        rate_service::resolve_for_order(&scope, chosen, &request, &self.fee_currency()).await
    }

    /// The ways to pay offered for this order.
    ///
    /// # Errors
    ///
    /// Container failures (a gateway that fails is left out).
    ///
    /// AI-DLC: unit storefront · story US-LW-checkout-payment-note
    pub async fn methods(&self) -> laravel::Result<Vec<CheckoutMethod>> {
        let context = PaymentContext::load().await?;
        let facts = CheckoutFacts {
            store_id: self.at.store.as_str().to_string(),
            currency: self.at.currency.code.as_str().to_string(),
            total: self.quote().total,
            country: self.draft.header.get("country").cloned().flatten().unwrap_or_default(),
        };
        Ok(context.gateways.checkout_methods(&facts, &context.snapshot).await)
    }

    /// Takes the payment method `key`, when it is offered.
    ///
    /// # Errors
    ///
    /// Outer: as [`Self::methods`]. Inner: it is not offered.
    ///
    /// AI-DLC: unit storefront · story US-LW-checkout-payment-note
    pub async fn answer_payment(&mut self, key: &str) -> laravel::Result<Result<(), NotOffered>> {
        if self.methods().await?.iter().any(|method| method.key == key) {
            self.draft.payment = Some(key.to_string());
            Ok(Ok(()))
        } else {
            Ok(Err(NotOffered("cart.validation.paymentMethod_required")))
        }
    }
}
