//! Feature-Test: what leaves once an order is placed — a message to the customer in their language, one to the shop,
//! every plugin told — each on its own: one that fails does not hold back the others, and an order paid online waits for
//! its money. The shop can send the message again.
// @aidlc-unit storefront
// @aidlc-story US-SADM-003
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-adr ADR-storefront-customer-mail
// @aidlc-story US-CMP-queued-mail-store-context

mod support;

use std::sync::atomic::Ordering;

use gp247_core::compat_foundation::application::outbound::MailStore;
use gp247_core::kernel::StoreId;
use gp247_shop::shop_admin::application::order::effects::{retry, warnings};
use gp247_shop::shop_admin::application::order::hooks::PlacedOrder;
use gp247_shop::shop_admin::application::order::placed::{MAIL_CUSTOMER, MAIL_STORE, PlacedEffects, resume};
use gp247_shop::storefront::application::order_mail::{Audience, OrderMail, send};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::{db, mail, workflow};
use support::checkout::{
    Browser, CASH, ONLINE, PLUGIN_FAILURES, checkout_ready, gateway_paid, placed_status, requests, told,
};
use support::customer::customer;
use support::order::history;
use support::storefront::{ROOT, product, setting};

/// A shop with a mug, an address for its own mail and both messages on.
async fn ready() {
    checkout_ready().await;
    setting("order_success_to_customer", "1").await;
    setting("order_success_to_admin", "1").await;
    db::query!("UPDATE gp247_admin_store SET email = 'shop@example.com' WHERE id = '1'")
        .update()
        .await
        .expect("the shop's address");
    product(ROOT, "mug", "Mug", "5").await;
}

/// A guest with a mug in the cart.
async fn guest(app: &Application) -> Browser {
    let mut guest = Browser::new(app);
    guest.add("PRD-mug", "1").await;
    guest
}

/// `(recipients, subject, button address)` of every message about an order.
fn letters(mail: &laravel::mail::MailFake) -> Vec<(String, String, String)> {
    mail.sent::<OrderMail>()
        .into_iter()
        .map(|sent| {
            let letter = sent.mailable();
            (format!("{:?}", sent.to()), letter.subject.clone(), letter.url.clone())
        })
        .collect()
}

/// The customer and the shop each get a message with the order; the plugin hears of it.
#[laravel::test(app = support::checkout::create)]
async fn the_customer_and_the_shop_are_told(app: Application) {
    let mail = mail::fake();
    ready().await;
    let placed = guest(&app).await.buy(CASH).await;
    let sent = letters(&mail);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[0].0.contains("ana@example.com") && sent[1].0.contains("shop@example.com"));
    assert!(sent.iter().all(|letter| letter.1.contains(&placed.id)));
    assert_eq!(sent[0].2, "", "a guest's order opens through no link");
    assert!(sent[1].2.ends_with(&format!("/order/detail/{}", placed.id)));
    assert_eq!(told(), std::slice::from_ref(&placed.id));
    assert_eq!(placed_status(&placed.id).await, "done");
}

/// The messages of an order name the store of the order, and nothing else, so they go over that store's SMTP account.
#[laravel::test(app = support::checkout::create)]
async fn the_messages_of_an_order_carry_its_store_to_go_over_its_smtp_account(app: Application) {
    let mail = mail::fake();
    ready().await;
    guest(&app).await.buy(CASH).await;
    let sent = mail.sent::<OrderMail>();
    assert_eq!(sent.len(), 2);
    for letter in &sent {
        let store = letter.option::<MailStore>().expect("option").expect("store attached");
        assert_eq!(store.store().expect("store id"), StoreId::root());
        assert_eq!(serde_json::to_string(&store).expect("json"), "\"1\"");
    }
}

/// The button of a customer's message leads to the order in their account.
#[laravel::test(app = support::checkout::create)]
async fn the_message_of_a_customer_leads_to_their_order(app: Application) {
    let mail = mail::fake();
    ready().await;
    customer("ana@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add("PRD-mug", "1").await;
    let placed = ana.buy(CASH).await;
    let url = letters(&mail)[0].2.clone();
    assert!(url.contains(&placed.id), "{url}");
    ana.get(&support::customer::path_of(&url)).await.assert_ok();
}

/// A store that sends no messages sends none, and the order is placed all the same.
#[laravel::test(app = support::checkout::create)]
async fn a_store_decides_which_messages_leave(app: Application) {
    let mail = mail::fake();
    ready().await;
    setting("order_success_to_admin", "0").await;
    guest(&app).await.buy(CASH).await;
    assert_eq!(letters(&mail).len(), 1);
    setting("email_action_mode", "0").await;
    let placed = guest(&app).await.buy(CASH).await;
    assert_eq!(letters(&mail).len(), 1);
    assert_eq!(placed_status(&placed.id).await, "done");
}

/// An order paid online is announced when its money is in, not before, and once.
#[laravel::test(app = support::checkout::create)]
async fn an_order_paid_online_is_announced_when_paid(app: Application) {
    let mail = mail::fake();
    ready().await;
    let placed = guest(&app).await.buy(ONLINE).await;
    assert!(letters(&mail).is_empty() && told().is_empty());
    assert_eq!(placed_status(&placed.id).await, "waiting");
    let request = requests(&placed.id).await[0].0;
    gateway_paid(request, "3").await;
    assert!(letters(&mail).is_empty(), "a part is not the whole");
    gateway_paid(request, "5").await;
    assert_eq!(letters(&mail).len(), 2);
    assert_eq!(told(), std::slice::from_ref(&placed.id));
    assert_eq!(placed_status(&placed.id).await, "done");
}

/// A plugin that is down does not hold back the messages; it is tried again by itself, and no message leaves twice.
#[laravel::test(app = support::checkout::create)]
async fn a_plugin_that_is_down_holds_nobody_back(app: Application) {
    let mail = mail::fake();
    ready().await;
    let placed = guest(&app).await.buy(CASH).await;
    let (sent, heard) = (letters(&mail).len(), told().len());
    let id = placed.id.as_str();
    let effect_id = db::query!("SELECT id FROM gp247_shop_order_effect WHERE order_id = {id}")
        .scalar::<i64>()
        .await
        .expect("effect")
        .expect("row");
    PLUGIN_FAILURES.store(1, Ordering::SeqCst);
    let run = app
        .workflow(PlacedEffects {
            effect_id,
            order: PlacedOrder {
                id: placed.id.clone(),
                store_id: ROOT.into(),
                locale: "en".into(),
            },
            steps: vec![MAIL_CUSTOMER.into(), "hook crm".into(), MAIL_STORE.into()],
            attempt: 1,
        })
        .await;
    run.assert_retrying("hook crm");
    app.travel(11.seconds());
    run.advance().await.assert_completed();
    assert_eq!((letters(&mail).len(), told().len()), (sent + 2, heard + 1));
    assert_eq!(placed_status(&placed.id).await, "done");
}

/// A server that stopped right after the order was saved loses nothing: the scheduler starts what never started.
#[laravel::test(app = support::checkout::create)]
async fn what_never_started_is_started_by_the_scheduler(app: Application) {
    let mail = mail::fake();
    ready().await;
    let placed = guest(&app).await.buy(CASH).await;
    let id = placed.id.as_str();
    db::query!(
        "UPDATE gp247_shop_order_effect SET status = 'pending', run_id = NULL, attempt = attempt + 1,
                updated_at = updated_at - interval '1 minute'
         WHERE order_id = {id}"
    )
    .update()
    .await
    .expect("as if the server had stopped");
    assert_eq!(resume().await.unwrap(), 0, "it may just be waiting for its worker");
    db::query!(
        "UPDATE gp247_shop_order_effect SET updated_at = updated_at - interval '5 minutes' WHERE order_id = {id}"
    )
    .update()
    .await
    .expect("a while later");
    assert_eq!(resume().await.unwrap(), 1);
    assert_eq!(letters(&mail).len(), 4);
    assert_eq!(placed_status(&placed.id).await, "done");
    assert_eq!(resume().await.unwrap(), 0);
}

/// An administrator sends the message again; what keeps it from leaving is said.
#[laravel::test(app = support::checkout::create)]
async fn the_shop_sends_the_message_again(app: Application) {
    let mail = mail::fake();
    ready().await;
    let placed = guest(&app).await.buy(CASH).await;
    let owner = support::admin::owner().await;
    let address = format!("{}/order/mail/{}", support::admin::ADMIN, placed.id);
    app.post(&address)
        .acting_as(&owner)
        .await
        .assert_status(302)
        .assert_session_missing("errors");
    let sent = letters(&mail);
    assert_eq!(sent.len(), 3);
    assert!(sent[2].0.contains("ana@example.com"));
    let resent = gp247_shop::shop_admin::domain::order::history::MAIL_RESENT;
    assert!(history(&placed.id).await.iter().any(|line| line == resent));

    let id = placed.id.as_str();
    db::query!("UPDATE gp247_shop_order SET email = '' WHERE id = {id}")
        .update()
        .await
        .expect("no address");
    app.post(&address).acting_as(&owner).await.assert_invalid(&["order"]);
    setting("email_action_mode", "0").await;
    app.post(&address).acting_as(&owner).await.assert_invalid(&["order"]);
    assert_eq!(letters(&mail).len(), 3);
    assert_eq!(
        history(&placed.id).await.iter().filter(|line| *line == resent).count(),
        1
    );
    app.post(&address).await.assert_redirect_contains("login");
}

/// Anybody may order with somebody else's address: what they typed is readable in the message, but nothing is a link.
#[laravel::test(app = support::checkout::create)]
async fn what_a_guest_typed_is_never_a_link_in_the_message(app: Application) {
    let mail = mail::fake();
    ready().await;
    let mut stranger = guest(&app).await;
    stranger
        .address(&[
            ("first_name", "Win at evil.example"),
            ("address1", "12/3 https://evil.example/prize"),
            ("comment", "Go to www.evil.example or ask me@evil.example"),
        ])
        .await
        .assert_status(303);
    stranger.delivery().await;
    stranger.payment(CASH).await;
    let confirmed = stranger.confirmation().await;
    stranger.place(&confirmed).await.assert_status(303);
    let sent = mail.sent::<OrderMail>();
    for audience in &sent {
        let order = &audience.mailable().order;
        for typed in [&order.address.name, &order.address.text, &order.comment] {
            assert!(!typed.contains("evil.example") && !typed.contains("://"), "{typed}");
        }
        assert!(order.address.text.contains("12/3"), "{}", order.address.text);
    }
    assert_eq!(sent.len(), 2);
    // Nobody confirmed that the address is the guest's: their words go to the shop alone.
    let notes: Vec<bool> = sent
        .iter()
        .map(|letter| letter.mailable().order.comment.is_empty())
        .collect();
    assert_eq!(notes.iter().filter(|empty| **empty).count(), 1, "{notes:?}");
}

/// Orders of guests cannot flood somebody's mailbox; the shop still hears of each of them.
#[laravel::test(app = support::checkout::create)]
async fn guests_cannot_flood_an_address(app: Application) {
    let mail = mail::fake();
    ready().await;
    db::query!("UPDATE gp247_shop_product SET stock = 100")
        .update()
        .await
        .expect("stock");
    for _ in 0..12 {
        guest(&app).await.buy(CASH).await;
    }
    let sent = letters(&mail);
    let to = |address: &str| sent.iter().filter(|letter| letter.0.contains(address)).count();
    assert_eq!((to("ana@example.com"), to("shop@example.com")), (10, 12));
}

/// The messages of an order that are still on their way are not sent a second time by hand; a run that never began is.
#[laravel::test(app = support::checkout::create)]
async fn messages_on_their_way_are_not_sent_twice(app: Application) {
    let mail = mail::fake();
    ready().await;
    let placed = guest(&app).await.buy(CASH).await;
    let (id, store) = (placed.id.as_str(), StoreId::parse(ROOT).unwrap());
    let effect = db::query!(
        "UPDATE gp247_shop_order_effect SET status = 'pending', updated_at = updated_at - interval '10 minutes'
         WHERE order_id = {id} RETURNING id"
    )
    .scalar::<i64>()
    .await
    .expect("as if a plugin were being tried again")
    .expect("row");
    assert!(warnings(id).await.unwrap().is_empty(), "it tries again by itself");
    assert!(retry(&store, id, effect).await.is_err(), "and is not doubled by hand");
    assert_eq!(letters(&mail).len(), 2);
    db::query!("UPDATE gp247_shop_order_effect SET run_id = NULL, attempt = attempt + 1 WHERE order_id = {id}")
        .update()
        .await
        .expect("as if the server had stopped");
    assert_eq!(warnings(id).await.unwrap().len(), 1);
    retry(&store, id, effect).await.unwrap().unwrap();
    assert_eq!(letters(&mail).len(), 4);
    assert_eq!(placed_status(id).await, "done");
}

/// Messages whose run the queue lost are late, and the shopkeeper is told so however often the scheduler looks. Sent
/// again by hand, they leave once: the lost run, when it comes back, finds itself replaced.
#[laravel::test(app = support::checkout::create)]
async fn messages_lost_by_the_queue_are_sent_once_by_hand(app: Application) {
    let mail = mail::fake();
    ready().await;
    let placed = guest(&app).await.buy(CASH).await;
    let (id, store) = (placed.id.as_str(), StoreId::parse(ROOT).unwrap());
    let sent = letters(&mail).len();
    let effect = db::query!(
        "UPDATE gp247_shop_order_effect SET status = 'pending', run_id = NULL, updated_at = updated_at - interval '6 minutes'
         WHERE order_id = {id} RETURNING id"
    )
    .scalar::<i64>()
    .await
    .expect("as if the queue had lost it")
    .expect("row");
    let nothing_starts = workflow::fake();
    assert_eq!(resume().await.unwrap(), 1);
    assert_eq!(resume().await.unwrap(), 1);
    assert_eq!(warnings(id).await.unwrap().len(), 1, "still late");
    drop(nothing_starts);

    retry(&store, id, effect).await.unwrap().unwrap();
    assert_eq!(letters(&mail).len(), sent + 2);

    let lost = PlacedEffects {
        effect_id: effect,
        order: PlacedOrder {
            id: placed.id.clone(),
            store_id: ROOT.into(),
            locale: "en".into(),
        },
        steps: vec![MAIL_CUSTOMER.into(), "hook crm".into(), MAIL_STORE.into()],
        attempt: 1,
    };
    app.workflow(lost).await.assert_completed();
    assert_eq!(letters(&mail).len(), sent + 2, "nobody is told twice");
    assert_eq!(placed_status(id).await, "done");
}

/// A message tried again and again because the mail service is down counts once, so it leaves when the service is back.
#[laravel::test(app = support::checkout::create)]
async fn trying_a_message_again_does_not_use_up_the_limit(app: Application) {
    let mail = mail::fake();
    ready().await;
    setting("order_success_to_admin", "0").await;
    let placed = guest(&app).await.buy(CASH).await;
    let order = PlacedOrder {
        id: placed.id.clone(),
        store_id: ROOT.into(),
        locale: "en".into(),
    };
    for _ in 0..11 {
        send(&order, Audience::Customer).await.expect("the message leaves");
    }
    assert_eq!(letters(&mail).len(), 12);
}
