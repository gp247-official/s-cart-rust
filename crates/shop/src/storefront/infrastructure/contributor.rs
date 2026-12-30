//! What the shop adds to every storefront page: display currency and switcher, category tree, brands, cart, wish list
//! and comparison list summaries, the feature switches, and on the home page the new products of block
//! `shop_product_home` (ADR-storefront-screen-context-contributors 3).
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-storefront-currency-display-precision
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-adr ADR-storefront-screen-context-contributors

use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::storefront::application::cms::store_content;
use gp247_front::storefront::application::contributors::{
    ContextContributor, Contribution, ContributionFuture, ContributionInput,
};
use serde_json::{Value, json};

use super::routes::{RouteUrls, currency_url};
use crate::storefront::application::cart::{EVENTS_SESSION_KEY, summary};
use crate::storefront::application::catalog_read::{CardContext, CatalogUrls, cards, catalog_now};
use crate::storefront::application::display_currency::{choice, display_currency};
use crate::storefront::application::listing::newest;
use crate::storefront::application::product_lists::{enabled, marks};
use crate::storefront::application::settings::storefront_settings;
use crate::storefront::application::taxonomy::taxonomy;
use crate::storefront::domain::product_list::ListKind;

/// Name of the home page block listing new products.
pub const HOME_PRODUCTS_BLOCK: &str = "shop_product_home";

/// The shop's contributor.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub struct ShopContributor;

impl ContextContributor for ShopContributor {
    fn contribute(&self, input: ContributionInput) -> ContributionFuture {
        Box::pin(contribute(input))
    }
}

async fn contribute(input: ContributionInput) -> laravel::Result<Contribution> {
    let profile = store_content(&input.store, &input.locale).await?.profile;
    let mut contribution = Contribution {
        commerce_events: input.session.pull::<Vec<Value>>(EVENTS_SESSION_KEY).unwrap_or_default(),
        ..Contribution::default()
    };
    let chosen = display_currency(&input.session, &profile.currency).await?;
    let taxonomy = taxonomy(&input.store, &input.locale).await?;
    let settings = storefront_settings(&input.store).await?;
    contribution.categories_tree = Some(taxonomy.tree(&|alias| RouteUrls.category(alias)));
    contribution.brands = Some(Value::Array(
        taxonomy
            .brands
            .iter()
            .map(|brand| json!({ "name": brand.name, "url": RouteUrls.brand(&brand.alias), "image_url": brand.image }))
            .collect(),
    ));
    contribution.features.push(("tags".into(), settings.tags));
    contribution.features.push(("customers".into(), true));
    let marks = marks(&input.session, &input.store);
    for kind in ListKind::ALL {
        contribution
            .features
            .push((kind.key().into(), enabled(&settings, kind)));
    }
    contribution.wishlist_summary = Some(json!({ "count": marks.count(ListKind::Wishlist) }));
    contribution.compare_summary = Some(json!({ "count": marks.count(ListKind::Compare) }));
    let Some((currency, currencies)) = chosen else {
        return Ok(contribution);
    };
    contribution.cart_summary = Some(serde_json::to_value(
        summary(&input.session, &input.store, &input.locale, &currency, &RouteUrls).await?,
    )?);
    if input.screen == ScreenId::Home {
        let context = CardContext {
            store: &input.store,
            locale: &input.locale,
            currency: &currency,
            settings: &settings,
            urls: &RouteUrls,
            now: catalog_now(),
            marks: &marks,
        };
        let ids = newest(
            input.store.as_str(),
            input.locale.as_str(),
            settings.home_products,
            context.now,
        )
        .await?;
        let products = cards(&context, &ids).await?;
        contribution
            .block_data
            .insert(HOME_PRODUCTS_BLOCK.into(), json!({ "products": products }));
    }
    contribution.currency = Some(choice(&currencies, currency, currency_url));
    Ok(contribution)
}
