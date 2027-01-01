//! From the confirmation page to the order (ADR-storefront-place-order-web decisions 3, 5 and 6): everything is checked
//! again in one fixed order — the token is this browser's, the goods can be sold, every step is answered, the delivery and
//! the way to pay are still offered, the figures are those that were on the page — then the order is placed and the
//! checkout wound up. Winding up can run any number of times, so a page sent twice ends at the same order with the same
//! empty cart.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-story US-LW-checkout-total-freshness
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-adr ADR-storefront-place-order-web
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

use gp247_core::kernel::StoreId;
use laravel::numeric::Decimal;

use super::draft::{forget, lines_mark, remember_order};
use super::{Checkout, Draft};
use crate::shop_admin::application::customer;
use crate::shop_admin::application::customer_address::{self, AddressSave};
use crate::shop_admin::application::order::place::{ChosenPayment, PlaceOrder, PlaceRefusal, Placed, place_order};
use crate::shop_admin::application::order::write::WebFacts;
use crate::shop_admin::domain::order::attributes::{ProductOption, encode};
use crate::shop_admin::domain::order::lines::OrderLine;
use crate::shop_admin::domain::order::money::places_of;
use crate::storefront::application::cart;
use crate::storefront::application::priced_cart::{BlockedLine, LineBlock};
use crate::storefront::application::visit::Visit;
use crate::storefront::domain::cart::Cart;
use crate::storefront::domain::checkout::Step;

/// Why a confirmed order was not placed, and so which page comes next.
///
/// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotPlaced {
    /// Lines that cannot be sold: back to the cart.
    Blocked(Vec<BlockedLine>),
    /// A step is not answered, or no longer: back to it, with a message (a translation key).
    Step(Step, &'static str),
    /// Something on the page changed: shown again before anything is ordered.
    Changed,
    /// The customer was locked or deleted: back to signing in.
    CustomerGone,
}

/// The order line of each line of the cart, at the quoted price.
fn order_lines(checkout: &Checkout) -> Result<Vec<OrderLine>, Vec<BlockedLine>> {
    let quote = checkout.quote();
    let mut broken = Vec::new();
    let lines = checkout
        .goods
        .lines
        .iter()
        .zip(&quote.lines)
        .filter_map(|(priced, figures)| {
            // WHY converted: the order keeps add-on prices in its own currency, like every other figure of the line.
            let options: Vec<ProductOption> = priced
                .options
                .iter()
                .map(|option| ProductOption {
                    group_id: option.group_id.clone(),
                    name: option.name.clone(),
                    add_price: gp247_core::kernel::round_half_away(
                        &checkout.at.currency.convert(&option.add_price),
                        places_of(checkout.at.currency.precision),
                    ),
                    slug: option.slug.clone(),
                })
                .collect();
            OrderLine::new(
                &priced.line.product_id,
                &priced.card.name,
                &priced.card.sku,
                priced.line.qty.clone(),
                figures.price.clone(),
                priced.tax_rate.clone(),
                encode(&options),
                checkout.settings.decimal_quantities,
            )
            .map_err(|_| {
                broken.push(BlockedLine {
                    key: priced.key.clone(),
                    name: priced.card.name.clone(),
                    reason: LineBlock::Quantity,
                });
            })
            .ok()
        })
        .collect();
    if broken.is_empty() { Ok(lines) } else { Err(broken) }
}

/// Places the order of `checkout`, confirmed on a page marked `quote_mark`.
///
/// # Errors
///
/// Outer: database, cache or container failures (nothing placed). Inner: what keeps it from being placed; the answers
/// that are no longer good are taken back, so the page shown next asks for them.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn place(
    visit: &dyn Visit,
    checkout: &mut Checkout,
    quote_mark: &str,
    web: WebFacts,
) -> laravel::Result<Result<Placed, NotPlaced>> {
    if !checkout.blocked.is_empty() || checkout.goods.lines.is_empty() {
        return Ok(Err(NotPlaced::Blocked(checkout.blocked.clone())));
    }
    let missing = checkout.step(Step::Confirm);
    if missing != Step::Confirm {
        return Ok(Err(NotPlaced::Step(missing, "cart.have_error")));
    }
    let needs = checkout.needs();
    if needs.shipping
        && let Some(chosen) = checkout.draft.rate.clone()
    {
        match checkout.settled_rate(visit, chosen).await? {
            Some(rate) => checkout.draft.rate = Some(rate),
            None => {
                checkout.draft.rate = None;
                checkout.keep(visit);
                return Ok(Err(NotPlaced::Step(Step::Shipping, "cart.shipping_rate_changed")));
            }
        }
    }
    let payment = if needs.payment {
        let key = checkout.draft.payment.clone().unwrap_or_default();
        match checkout.methods().await?.into_iter().find(|method| method.key == key) {
            Some(method) => Some(ChosenPayment {
                key: method.key,
                offline: method.offline,
            }),
            None => {
                checkout.draft.payment = None;
                checkout.keep(visit);
                return Ok(Err(NotPlaced::Step(
                    Step::Payment,
                    "cart.validation.paymentMethod_required",
                )));
            }
        }
    } else {
        None
    };
    if !checkout.quote_matches(quote_mark)? {
        checkout.keep(visit);
        return Ok(Err(NotPlaced::Changed));
    }
    let lines = match order_lines(checkout) {
        Ok(lines) => lines,
        Err(broken) => return Ok(Err(NotPlaced::Blocked(broken))),
    };
    let quote = checkout.quote();
    let rate = checkout.rate().cloned();
    let comment = Some(checkout.draft.comment.as_str()).filter(|comment| !comment.is_empty());
    let placed = place_order(&PlaceOrder {
        store: &checkout.at.store,
        customer: checkout.customer.as_ref().map(|account| account.id.as_str()),
        header: &checkout.draft.header,
        comment,
        currency: &checkout.at.currency,
        lines: &lines,
        quote: &quote,
        sale: &checkout.settings.sale,
        payment: payment.as_ref(),
        shipping: rate.as_ref(),
        web,
        token: &checkout.draft.token,
        locale: &checkout.at.locale,
    })
    .await?;
    Ok(placed.map_err(|refusal| match refusal {
        PlaceRefusal::OutOfStock(index) => NotPlaced::Blocked(
            checkout
                .goods
                .lines
                .get(index)
                .map(|priced| BlockedLine {
                    key: priced.key.clone(),
                    name: priced.card.name.clone(),
                    reason: LineBlock::OverStock,
                })
                .into_iter()
                .collect(),
        ),
        PlaceRefusal::CustomerGone => NotPlaced::CustomerGone,
    }))
}

/// `cart` without what was ordered: the lines of `ordered`, or only the quantity ordered when more was added meanwhile.
fn without(mut cart: Cart, ordered: &Cart) -> Cart {
    for (key, line) in &ordered.lines {
        let left = cart.lines.get(key).map(|now| now.qty.clone() - &line.qty);
        match left {
            Some(left) if left > Decimal::from(0) => {
                let _ = cart.set_quantity(key, left);
            }
            Some(_) => cart.remove(key),
            None => {}
        }
    }
    cart
}

/// Winds the checkout of `store` up after `draft` made order `id`: what was ordered leaves the cart, the answers are
/// forgotten and this browser may open the order again. `ordered` is what this request ordered; `None` when an earlier
/// one did. Safe to run again: a page sent twice saves the session twice and the last one wins, so the request that found
/// the order already made clears the cart as well.
///
/// # Errors
///
/// No valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub fn complete(
    visit: &dyn Visit,
    store: &StoreId,
    draft: &Draft,
    ordered: Option<&Cart>,
    id: &str,
) -> laravel::Result<()> {
    let now = cart::load(visit);
    match ordered {
        Some(ordered) => cart::save(visit, &without(now, ordered)),
        // WHY by mark: the cart of another store, or one filled since, is not what was ordered.
        None if lines_mark(&now, store)? == draft.lines_mark => {
            let mut left = now;
            left.lines.retain(|_, line| line.store_id != store.as_str());
            cart::save(visit, &left);
        }
        None => {}
    }
    forget(visit, store);
    remember_order(visit, id, &draft.token);
    Ok(())
}

/// Keeps the address of the order in the customer's book, when they asked for it. The order is placed already: a refusal
/// or a failure is reported and changes nothing.
///
/// AI-DLC: unit storefront · story US-LW-customer-address-add
pub async fn save_address(customer: &str, draft: &Draft, locale: &gp247_core::kernel::Locale) {
    if !draft.save_address {
        return;
    }
    if let Err(error) = try_save_address(customer, draft, locale).await {
        laravel::report(error);
    }
}

async fn try_save_address(customer: &str, draft: &Draft, locale: &gp247_core::kernel::Locale) -> laravel::Result<()> {
    let Some(record) = customer::find(customer, &None).await? else {
        return Ok(());
    };
    let get = |key: &str| draft.header.get(key).cloned().flatten().unwrap_or_default();
    let mut address = draft.address_block();
    // WHY: the book names the address again from its own columns.
    address.remove("address_meta");
    let saved = customer_address::save(
        &record,
        None,
        &AddressSave {
            first_name: get("first_name"),
            last_name: get("last_name"),
            kana: Some((get("first_name_kana"), get("last_name_kana"))),
            phone: get("phone"),
            by_shopper: true,
            address,
            locale: locale.clone(),
        },
    )
    .await?;
    if let Err(problems) = saved {
        tracing::info!(
            customer,
            ?problems,
            "the address of an order does not fit the address book"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storefront::domain::cart::CartLine;

    fn cart_of(lines: &[(&str, &str)]) -> Cart {
        let mut cart = Cart::default();
        for (product, qty) in lines {
            cart.add(CartLine {
                product_id: (*product).into(),
                options: Default::default(),
                qty: qty.parse().unwrap(),
                store_id: "1".into(),
            })
            .unwrap();
        }
        cart
    }

    #[test]
    fn only_what_was_ordered_leaves_the_cart() {
        let left = without(
            cart_of(&[("mug", "3"), ("cup", "1"), ("hat", "1")]),
            &cart_of(&[("mug", "2"), ("cup", "1"), ("gone", "1")]),
        );
        assert_eq!(left, cart_of(&[("mug", "1"), ("hat", "1")]));
    }
}
