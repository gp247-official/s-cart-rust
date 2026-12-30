//! Feature-Test: what the shopper saw is what the order charges — tax, promotion, options, another currency with no
//! decimals — and the figures of the order always add up.
// @aidlc-unit storefront
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-LW-checkout-total-freshness
// @aidlc-story US-LW-006
// @aidlc-adr ADR-storefront-money-currency-precision

mod support;

use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use support::checkout::{Browser, CASH, Order, checkout_ready, d, goes_to, order_of};
use support::storefront::{ROOT, attribute_group, option, product, promotion, setting};

/// `(price, qty, tax, total_price)` of the lines of order `id`, by product.
async fn lines(id: &str) -> Vec<(Decimal, Decimal, Decimal, Decimal)> {
    db::query!(
        "SELECT price, qty, tax, total_price FROM gp247_shop_order_detail WHERE order_id = {id} ORDER BY product_id"
    )
    .select_as()
    .await
    .expect("lines")
}

/// Amounts of the total rows of order `id`, by code.
async fn rows(id: &str) -> Vec<(String, Decimal)> {
    db::query!("SELECT code, value FROM gp247_shop_order_total WHERE order_id = {id} ORDER BY sort, code")
        .select_as()
        .await
        .expect("totals")
}

/// Every product pays the tax of the store.
async fn taxed() {
    db::query!("UPDATE gp247_shop_product SET tax_id = 'auto'")
        .update()
        .await
        .expect("tax");
}

/// The figures of `order` add up.
fn adds_up(order: &Order) {
    assert_eq!(
        order.subtotal.clone() + &order.tax + &order.shipping,
        order.total,
        "{order:?}"
    );
    assert_eq!(order.balance, order.total);
}

/// Places what is in the cart of `guest`; returns the confirmation page and the order.
async fn buy(guest: &mut Browser) -> (String, Order) {
    let confirmed = guest.confirm(CASH).await;
    guest.place(&confirmed).await.assert_status(303);
    (
        confirmed.html.clone(),
        order_of(&confirmed.token).await.expect("the order was placed"),
    )
}

/// The tax of the store is on the confirmation page and in the order, line by line.
#[laravel::test(app = support::checkout::create)]
async fn the_tax_shown_is_the_tax_charged(app: Application) {
    checkout_ready().await;
    let tax = support::catalog::tax(ROOT, "VAT", "10").await;
    setting("product_tax", &tax).await;
    let mug = product(ROOT, "mug", "Mug", "5.55").await;
    let hat = product(ROOT, "hat", "Hat", "9.99").await;
    taxed().await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "3").await;
    guest.add(&hat, "1").await;
    let (page, order) = buy(&mut guest).await;
    adds_up(&order);
    let taxes = lines(&order.id)
        .await
        .into_iter()
        .fold(Decimal::from(0), |sum, line| sum + line.2);
    assert_eq!(taxes, order.tax, "the tax of the order is the sum of its lines");
    assert_eq!(order.tax, d("2.67"), "1.67 and 1.00");
    assert!(page.contains("$2.67"));
    assert!(page.contains(&format!("${}", order.total)), "{}", order.total);
}

/// The promotion of the moment and the price of the chosen option are what the line costs.
#[laravel::test(app = support::checkout::create)]
async fn a_line_costs_the_promotion_and_its_options(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    promotion(&mug, "4").await;
    let group = attribute_group(ROOT, "Size").await;
    let large = option(&mug, &group, "Large", "1.5").await;
    let mut guest = Browser::new(&app);
    let name = format!("attr[{group}]");
    guest
        .post(
            "/cart_add",
            &[
                ("product_id", mug.as_str()),
                ("qty", "2"),
                (name.as_str(), large.as_str()),
            ],
        )
        .await
        .assert_status(303);
    let (_, order) = buy(&mut guest).await;
    adds_up(&order);
    assert_eq!(order.subtotal, d("11"));
    assert_eq!(lines(&order.id).await[0].0, d("5.5"));
    let id = order.id.as_str();
    let attribute = db::query!("SELECT attribute FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar::<String>()
        .await
        .expect("line")
        .expect("attribute");
    assert!(attribute.contains("Large"), "{attribute}");
}

/// Adds `qty` of `product` with `option` of `group`.
async fn add_option(guest: &mut Browser, product: &str, group: &str, option: &str, qty: &str) {
    let name = format!("attr[{group}]");
    guest
        .post(
            "/cart_add",
            &[("product_id", product), ("qty", qty), (name.as_str(), option)],
        )
        .await
        .assert_status(303);
}

/// What was chosen, its extra price and the code of the variant are read in the cart, before ordering and on the order.
#[laravel::test(app = support::checkout::create)]
async fn the_variant_and_its_extra_price_are_read_everywhere(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let group = attribute_group(ROOT, "Size").await;
    let large = option(&mug, &group, "Large", "1.5").await;
    let small = option(&mug, &group, "Small", "0").await;
    db::query!("UPDATE gp247_shop_product_attribute SET slug = 'mug-l' WHERE id::text = {large}")
        .update()
        .await
        .expect("slug");
    let mut guest = Browser::new(&app);
    add_option(&mut guest, &mug, &group, &large, "1").await;
    add_option(&mut guest, &mug, &group, &small, "1").await;
    guest
        .get("/cart")
        .await
        .assert_see("Size: Large (+$1.50)")
        .assert_see(r#"data-testid="storefront-cart-option-slug">mug-l<"#)
        .assert_see("Size: Small<");
    let confirmed = guest.confirm(CASH).await;
    guest
        .get("/checkout-confirm")
        .await
        .assert_see("Size: Large (+$1.50)")
        .assert_see(r#"data-testid="storefront-checkout-option-slug">mug-l<"#)
        .assert_see("Size: Small<");
    let order = {
        guest.place(&confirmed).await;
        order_of(&confirmed.token).await.expect("order")
    };
    guest
        .get(&format!("/order-success?order={}", order.id))
        .await
        .assert_see("Size: Large (+$1.50)")
        .assert_see(r#"-option-slug">mug-l<"#)
        .assert_see("Size: Small<");
}

/// Two variants of a product reach its minimum quantity together; below it, nothing can be ordered.
#[laravel::test(app = support::checkout::create)]
async fn variants_reach_the_minimum_together(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    db::query!("UPDATE gp247_shop_product SET minimum = 3 WHERE id = {mug}")
        .update()
        .await
        .expect("minimum");
    let group = attribute_group(ROOT, "Colour").await;
    let red = option(&mug, &group, "Red", "0").await;
    let blue = option(&mug, &group, "Blue", "0").await;
    let mut guest = Browser::new(&app);
    add_option(&mut guest, &mug, &group, &red, "2").await;
    assert!(
        goes_to(&guest.get("/checkout").await).starts_with("/cart"),
        "two of three"
    );
    add_option(&mut guest, &mug, &group, &blue, "1").await;
    let (_, order) = buy(&mut guest).await;
    assert_eq!(order.subtotal, d("15"));
}

/// In a currency without decimals no figure of the order has any, and they still add up.
#[laravel::test(app = support::checkout::create)]
async fn a_currency_without_decimals_has_none_anywhere(app: Application) {
    checkout_ready().await;
    let tax = support::catalog::tax(ROOT, "VAT", "8").await;
    setting("product_tax", &tax).await;
    db::query!("UPDATE gp247_shop_currency SET exchange_rate = 23456.7 WHERE code = 'VND'")
        .update()
        .await
        .expect("an odd rate");
    let mug = product(ROOT, "mug", "Mug", "1.23").await;
    taxed().await;
    let mut guest = Browser::new(&app);
    guest.get("/currency/VND").await;
    guest.add(&mug, "3").await;
    let (_, order) = buy(&mut guest).await;
    assert_eq!(order.currency, "VND");
    adds_up(&order);
    let mut amounts = vec![
        order.subtotal.clone(),
        order.tax.clone(),
        order.shipping.clone(),
        order.total.clone(),
    ];
    for (price, _, tax, total) in lines(&order.id).await {
        amounts.extend([price, tax, total]);
    }
    amounts.extend(rows(&order.id).await.into_iter().map(|row| row.1));
    for amount in amounts {
        assert_eq!(amount.round(0), amount, "a fraction of a dong");
    }
    assert_eq!(order.shipping, d("70370"), "3 dollars");
    assert_eq!(order.tax, d("6924"));
    assert_eq!(order.subtotal, d("86556"), "three times 28 852");
}

/// The rate of the moment is kept on the order: a later change of the currency does not touch it.
#[laravel::test(app = support::checkout::create)]
async fn the_order_keeps_the_exchange_rate_of_its_day(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "2").await;
    let mut guest = Browser::new(&app);
    guest.get("/currency/VND").await;
    guest.add(&mug, "1").await;
    let (_, order) = buy(&mut guest).await;
    db::query!("UPDATE gp247_shop_currency SET exchange_rate = 30000 WHERE code = 'VND'")
        .update()
        .await
        .expect("rate");
    let id = order.id.as_str();
    let rate = db::query!("SELECT exchange_rate::numeric FROM gp247_shop_order WHERE id = {id}")
        .scalar::<Decimal>()
        .await
        .expect("order")
        .expect("rate");
    assert_eq!(rate, d("25000"));
    guest
        .get(&format!("/order-success?order={id}"))
        .await
        .assert_see("125.000");
}

/// Changing the currency after the confirmation page was shown asks to confirm again in the new one.
#[laravel::test(app = support::checkout::create)]
async fn another_currency_is_confirmed_again(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "2").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    let confirmed = guest.confirm(CASH).await;
    guest.get("/currency/VND").await;
    guest.place(&confirmed).await.assert_status(303);
    assert!(support::checkout::all_orders().await.is_empty());
}

/// A price so small that the chosen currency cannot show it is not given away: the product is not for sale in it.
#[laravel::test(app = support::checkout::create)]
async fn a_price_that_rounds_to_nothing_is_not_given_away(app: Application) {
    checkout_ready().await;
    db::query!("UPDATE gp247_shop_currency SET exchange_rate = 0.1 WHERE code = 'VND'")
        .update()
        .await
        .expect("a strong currency");
    let pin = product(ROOT, "pin", "Pin", "1.23").await;
    let gift = product(ROOT, "gift", "Gift", "0").await;
    let mut guest = Browser::new(&app);
    guest.add(&pin, "1").await;
    guest.get("/currency/VND").await;
    assert_eq!(support::checkout::goes_to(&guest.get("/checkout").await), "/cart");
    guest.get("/currency/USD").await;
    let (_, order) = buy(&mut guest).await;
    assert_eq!(order.subtotal, d("1.23"), "it is for sale in the currency of the shop");
    guest.get("/currency/VND").await;
    guest.add(&gift, "1").await;
    let (_, order) = buy(&mut guest).await;
    assert_eq!(order.subtotal, d("0"), "what the shop gives away stays free");
}

/// What an option adds is written on the order with the decimals of its currency.
#[laravel::test(app = support::checkout::create)]
async fn an_option_is_recorded_without_decimals_the_currency_has_not(app: Application) {
    checkout_ready().await;
    db::query!("UPDATE gp247_shop_currency SET exchange_rate = 23456.7 WHERE code = 'VND'")
        .update()
        .await
        .expect("an odd rate");
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let group = attribute_group(ROOT, "Size").await;
    let large = option(&mug, &group, "Large", "1.11").await;
    let mut guest = Browser::new(&app);
    guest.get("/currency/VND").await;
    let name = format!("attr[{group}]");
    let form = [
        ("product_id", mug.as_str()),
        ("qty", "1"),
        (name.as_str(), large.as_str()),
    ];
    guest.post("/cart_add", &form).await.assert_status(303);
    let (_, order) = buy(&mut guest).await;
    let id = order.id.as_str();
    let attribute = db::query!("SELECT attribute FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar::<String>()
        .await
        .expect("line")
        .expect("attribute");
    assert!(attribute.contains("26037"), "{attribute}");
    assert!(!attribute.contains("26036.9"), "{attribute}");
}
