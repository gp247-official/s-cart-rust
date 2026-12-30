//! Registry of what other crates add to every storefront screen (the shop's currency, categories, brands and cart
//! summary; block data of the home page), declared in a provider's `config` hook and locked when front registers.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-screen-context-contributors

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use gp247_core::kernel::{Currency, Locale, StoreId};
use laravel::config::Config;
use laravel::prelude::Session;
use serde_json::{Map, Value};

use crate::frontend_template_dev::domain::common_context::CurrencyItem;
use crate::frontend_template_dev::domain::screen::ScreenId;

/// What a contributor reads.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Clone)]
pub struct ContributionInput {
    /// Store of the request.
    pub store: StoreId,
    /// Language of the page.
    pub locale: Locale,
    /// Screen being rendered.
    pub screen: ScreenId,
    /// Session of the request (the cart, the chosen currency).
    pub session: Session,
}

/// The display currency of the page, its switcher entry and the switcher list.
///
/// AI-DLC: unit storefront · story US-storefront-currency-display-precision
#[derive(Debug, Clone)]
pub struct DisplayCurrencyChoice {
    /// Currency amounts are converted to and formatted with.
    pub currency: Currency,
    /// `currency` in the data map.
    pub item: CurrencyItem,
    /// `currencies` in the data map.
    pub choices: Vec<CurrencyItem>,
}

/// What a contributor adds; fields it leaves `None` stay as they are.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Debug, Clone, Default)]
pub struct Contribution {
    /// Display currency.
    pub currency: Option<DisplayCurrencyChoice>,
    /// `categories_tree`.
    pub categories_tree: Option<Value>,
    /// `brands`.
    pub brands: Option<Value>,
    /// `cart_summary`.
    pub cart_summary: Option<Value>,
    /// `wishlist_summary`.
    pub wishlist_summary: Option<Value>,
    /// `compare_summary`.
    pub compare_summary: Option<Value>,
    /// `features.<name>` switches.
    pub features: Vec<(String, bool)>,
    /// `block_data.<block>` values.
    pub block_data: Map<String, Value>,
    /// `commerce_events` of the page (events kept for the next page included).
    pub commerce_events: Vec<Value>,
}

/// Future a contributor returns.
pub type ContributionFuture = Pin<Box<dyn Future<Output = laravel::Result<Contribution>> + Send>>;

/// Something that adds to every storefront screen.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub trait ContextContributor: Send + Sync + 'static {
    /// What to add for `input`; an error is logged and the page renders without it.
    fn contribute(&self, input: ContributionInput) -> ContributionFuture;
}

/// Contributors declared so far.
#[derive(Clone, Default)]
pub struct ContextContributors {
    entries: Vec<(String, Arc<dyn ContextContributor>)>,
    errors: Vec<String>,
}

impl ContextContributors {
    /// Adds the contributor of `owner`; one per owner.
    pub fn add(&mut self, owner: &str, contributor: Arc<dyn ContextContributor>) -> &mut Self {
        if self.entries.iter().any(|(existing, _)| existing == owner) {
            self.errors.push(format!(
                "a storefront context contributor of `{owner}` is already registered"
            ));
        } else {
            self.entries.push((owner.to_string(), contributor));
        }
        self
    }

    /// Locks the registry.
    ///
    /// # Errors
    ///
    /// Every refused registration.
    pub fn lock(self) -> Result<LockedContributors, Vec<String>> {
        if self.errors.is_empty() {
            Ok(LockedContributors(self.entries.into_iter().map(|(_, c)| c).collect()))
        } else {
            Err(self.errors)
        }
    }
}

/// The locked contributors, in registration order.
#[derive(Clone)]
pub struct LockedContributors(pub Arc<[Arc<dyn ContextContributor>]>);

impl Default for LockedContributors {
    fn default() -> Self {
        Self(Arc::from(Vec::new()))
    }
}

/// Contributors of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn context_contributors(config: &mut Config) -> &mut ContextContributors {
    if config.get::<ContextContributors>().is_none() {
        config.set(ContextContributors::default());
    }
    config
        .get_mut::<ContextContributors>()
        .expect("contributors were inserted just above")
}

/// Merges `next` into `into`: a later contributor's value replaces an earlier one.
pub fn merge(into: &mut Contribution, next: Contribution) {
    if next.currency.is_some() {
        into.currency = next.currency;
    }
    if next.categories_tree.is_some() {
        into.categories_tree = next.categories_tree;
    }
    if next.brands.is_some() {
        into.brands = next.brands;
    }
    if next.cart_summary.is_some() {
        into.cart_summary = next.cart_summary;
    }
    if next.wishlist_summary.is_some() {
        into.wishlist_summary = next.wishlist_summary;
    }
    if next.compare_summary.is_some() {
        into.compare_summary = next.compare_summary;
    }
    into.features.extend(next.features);
    into.block_data.extend(next.block_data);
    into.commerce_events.extend(next.commerce_events);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;

    impl ContextContributor for Nothing {
        fn contribute(&self, _input: ContributionInput) -> ContributionFuture {
            Box::pin(async { Ok(Contribution::default()) })
        }
    }

    #[test]
    fn one_contributor_per_owner() {
        let mut contributors = ContextContributors::default();
        contributors
            .add("shop", Arc::new(Nothing))
            .add("cms", Arc::new(Nothing));
        assert_eq!(contributors.clone().lock().map(|l| l.0.len()).ok(), Some(2));
        contributors.add("shop", Arc::new(Nothing));
        assert_eq!(contributors.lock().err().map(|e| e.len()), Some(1));
    }

    #[test]
    fn later_values_replace_earlier_ones_and_block_data_adds_up() {
        let mut total = Contribution {
            brands: Some(Value::from(1)),
            wishlist_summary: Some(Value::from(1)),
            block_data: Map::from_iter([("a".to_string(), Value::from(1))]),
            ..Contribution::default()
        };
        merge(
            &mut total,
            Contribution {
                brands: Some(Value::from(2)),
                features: vec![("wishlist".into(), false)],
                block_data: Map::from_iter([("b".to_string(), Value::from(2))]),
                ..Contribution::default()
            },
        );
        assert_eq!(total.brands, Some(Value::from(2)));
        assert_eq!(
            total.wishlist_summary,
            Some(Value::from(1)),
            "a value no later contributor gives stays"
        );
        assert_eq!(total.block_data.len(), 2);
        assert_eq!(total.features.len(), 1);
    }
}
