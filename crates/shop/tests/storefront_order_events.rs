//! Feature-Test: what the pages tell the site's own analytics — the checkout begun once, the purchase once and only when
//! the order counts as sold — without anything about the person.
// @aidlc-unit storefront
// @aidlc-story US-LW-commerce-tracking-events
// @aidlc-adr ADR-storefront-customer-mail

mod support;

use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::checkout::{Browser, CASH, ONLINE, checkout_ready, gateway_paid, requests};
use support::storefront::{ROOT, product};

/// The events on page `html` named `name`.
fn events(html: &str, name: &str) -> Vec<Value> {
    let Some(start) = html.find(r#"id="gp247-commerce-events">"#) else {
        return Vec::new();
    };
    let text = &html[start + r#"id="gp247-commerce-events">"#.len()..];
    let text = text.split("</script>").next().unwrap_or_default();
    let all: Vec<Value> = serde_json::from_str(text).expect("events");
    all.into_iter().filter(|event| event["event"] == name).collect()
}

/// One `begin_checkout` for a whole checkout, one `purchase` for a whole order, with its figures and no personal data.
#[laravel::test(app = support::checkout::create)]
async fn a_sale_is_reported_once(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "2").await;
    let first = guest.get("/checkout").await.text();
    let begun = events(&first, "begin_checkout");
    assert_eq!(begun.len(), 1);
    assert_eq!(
        (begun[0]["value"].clone(), begun[0]["currency"].clone()),
        (json!("10.00"), json!("USD"))
    );
    assert!(events(&guest.get("/checkout").await.text(), "begin_checkout").is_empty());
    let placed = guest.buy(CASH).await;

    let page = format!("/order-success?order={}", placed.id);
    let html = guest.get(&page).await.text();
    let sold = events(&html, "purchase");
    assert_eq!(sold.len(), 1);
    assert_eq!(sold[0]["transaction_id"], json!(placed.id));
    assert_eq!(
        (sold[0]["value"].clone(), sold[0]["shipping"].clone()),
        (json!("13.00"), json!("3.00"))
    );
    assert_eq!(sold[0]["items"][0]["id"], json!(mug));
    let text = sold[0].to_string();
    for personal in ["ana@example.com", "Lee", "0901234567", "Main St"] {
        assert!(!text.contains(personal), "{text}");
    }
    assert!(events(&guest.get(&page).await.text(), "purchase").is_empty(), "once");
}

/// An order waiting for its gateway is not a sale; it is one when its money is in.
#[laravel::test(app = support::checkout::create)]
async fn an_order_paid_online_is_a_sale_when_paid(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    let placed = guest.buy(ONLINE).await;
    let page = format!("/order-success?order={}", placed.id);
    assert!(events(&guest.get(&page).await.text(), "purchase").is_empty());
    gateway_paid(requests(&placed.id).await[0].0, "8").await;
    assert_eq!(events(&guest.get(&page).await.text(), "purchase").len(), 1);
    assert!(events(&guest.get(&page).await.text(), "purchase").is_empty());
}
