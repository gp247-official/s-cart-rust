//! The messages about an order (ADR-storefront-customer-mail decisions 3, 4 and 7): to the customer in the language they
//! ordered in, to the shop in its own. Built by the worker from what the order stored, so the figures are those of the
//! order whatever the prices and rates are by then.
// @aidlc-unit storefront
// @aidlc-story US-SADM-003
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-adr ADR-storefront-customer-mail

use std::collections::BTreeMap;

use gp247_core::compat_foundation::application::outbound;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::routes::normalize_prefix;
use gp247_core::kernel::{Locale, StoreId};
use gp247_front::storefront::application::cms::store_language;
use laravel::cache;
use laravel::mail::{Mailable, Message};
use laravel::rate_limit::{self, Limit};
use laravel::time::ToSpan;
use laravel::view::{data, view};
use serde::Serialize;

use super::mail::{Sender, greeted, mail_is_on, message_from, sender, sends, unlinked};
use super::order_view::{OrderView, order_view};
use crate::payment_request::application::digest::sha256_hex;
use crate::shop_admin::application::order::hooks::PlacedOrder;

/// Setting of the message to the customer.
const TO_CUSTOMER: &str = "order_success_to_customer";
/// Setting of the message to the shop.
const TO_STORE: &str = "order_success_to_admin";
/// Messages about orders of guests one address gets in an hour.
const GUEST_MAILS_PER_HOUR: u32 = 10;

/// Who a message about an order is for.
///
/// AI-DLC: unit storefront · story US-SADM-003
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Who ordered.
    Customer,
    /// The shop.
    Store,
}

impl Audience {
    /// Group of its texts.
    fn texts(self) -> &'static str {
        match self {
            Self::Customer => "email.order_placed",
            Self::Store => "email.order_received",
        }
    }

    /// Setting turning it on.
    fn setting(self) -> &'static str {
        match self {
            Self::Customer => TO_CUSTOMER,
            Self::Store => TO_STORE,
        }
    }
}

/// A message about an order.
///
/// AI-DLC: unit storefront · story US-SADM-003
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct OrderMail {
    /// The store it speaks for.
    pub sender: Sender,
    /// Subject.
    pub subject: String,
    /// Greeting.
    pub title: String,
    /// Paragraph before the order.
    pub intro: String,
    /// The order.
    pub order: OrderView,
    /// Labels of the order, by name.
    pub labels: BTreeMap<String, String>,
    /// Label of the button (blank: no button).
    pub button: String,
    /// Where the button leads.
    pub url: String,
}

impl std::fmt::Debug for OrderMail {
    /// Names the order only: the rest is personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OrderMail")
            .field("order", &self.order.id)
            .finish_non_exhaustive()
    }
}

impl Mailable for OrderMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(message_from(&self.sender).subject(self.subject.as_str()).view(view(
            "shop::mail.order",
            data! { letter => self, sender => self.sender },
        )))
    }
}

/// Labels the message prints, each from an existing text of the shop.
const LABELS: [(&str, &str); 9] = [
    ("order", "order.id"),
    ("date", "order.date"),
    ("product", "order.product"),
    ("qty", "order.qty"),
    ("price", "order.price"),
    ("address", "order.address"),
    ("payment_method", "order.payment_method"),
    ("shipping_method", "order.shipping_method"),
    ("comment", "order.note"),
];

/// The message about `order` for `audience` in `locale`.
async fn letter(order_id: &str, audience: Audience, locale: &Locale) -> laravel::Result<Option<(String, OrderMail)>> {
    // WHY twice through the store: the texts come with the sender, whose store only the order knows.
    let store = laravel::db::query!("SELECT COALESCE(store_id, '1') FROM gp247_shop_order WHERE id = {order_id}")
        .scalar::<String>()
        .await?;
    let Some(store) = store.map(|id| StoreId::parse(&id).unwrap_or_else(|_| StoreId::root())) else {
        return Ok(None);
    };
    let (sender, texts) = sender(&store, locale).await?;
    let Some(mut order) = order_view(order_id, &texts).await? else {
        return Ok(None);
    };
    let to = match audience {
        Audience::Customer => order.address.email.trim().to_string(),
        Audience::Store => sender.email.trim().to_string(),
    };
    if to.is_empty() {
        return Ok(None);
    }
    let name = greeted(&order.address.name);
    // WHY: anybody may order with somebody else's address, so nothing they typed may be a link in a message of the shop.
    for typed in [
        &mut order.address.name,
        &mut order.address.phone,
        &mut order.address.text,
        &mut order.comment,
    ] {
        *typed = unlinked(typed);
    }
    // WHY: nobody confirmed that this address belongs to the guest, so the shop does not carry their words to it. The shop
    // reads the note in its own message.
    if matches!(audience, Audience::Customer) && order.customer_id == "0" {
        order.comment.clear();
    }
    let filled = [
        ("store", sender.name.as_str()),
        ("name", name.as_str()),
        ("id", order.id.as_str()),
    ];
    let group = audience.texts();
    let text = |part: &str| texts.get(&format!("{group}.{part}"), &filled);
    let (button, url) = match audience {
        // WHY none for a guest: their order opens only in the browser they ordered with, never through a link.
        Audience::Customer if order.customer_id == "0" => (String::new(), String::new()),
        Audience::Customer => {
            let path = crate::storefront::infrastructure::routes::order_path(&order.id, locale);
            (text("button"), format!("{}{path}", sender.url))
        }
        Audience::Store => {
            let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
            let path = format!("/{}/order/detail/{}", prefix.trim_matches('/'), order.id);
            (text("button"), laravel::url::to(&path))
        }
    };
    let letter = OrderMail {
        subject: text("subject"),
        title: text("title"),
        intro: text("intro"),
        labels: LABELS
            .iter()
            .map(|(name, key)| ((*name).to_string(), texts.get(key, &[])))
            .collect(),
        button,
        url,
        order,
        sender,
    };
    Ok(Some((to, letter)))
}

/// Language of the message to `audience`: the one the customer ordered in, the store's own for the shop.
async fn language(store: &StoreId, audience: Audience, ordered_in: &str) -> laravel::Result<Locale> {
    if audience == Audience::Customer
        && let Ok(locale) = Locale::parse(ordered_in)
    {
        return Ok(locale);
    }
    let own = store_language(store).await?;
    Ok(Locale::parse(&own).unwrap_or_else(|_| Locale::fallback()))
}

/// Whether another message about an order of a guest may go to `address`: nobody has confirmed that it is theirs, so the
/// shop must not be a way to flood it. The shopkeeper can still send one by hand. Each order counts once, however often
/// its message is tried again.
async fn guest_may_be_written(address: &str, order_id: &str) -> laravel::Result<bool> {
    if !cache::add(&format!("gp247-guest-order-mail-of|{order_id}"), true, 1.day()).await? {
        return Ok(true);
    }
    let counter = format!("gp247-guest-order-mail|{}", sha256_hex(&address.to_lowercase()));
    Ok(rate_limit::attempt(&counter, Limit::per_hour(GUEST_MAILS_PER_HOUR))
        .await?
        .is_ok())
}

/// Sends the message about a placed order to `audience`, when the store wants it and knows where to send it.
///
/// # Errors
///
/// Database or mail failures (the workflow tries again).
///
/// AI-DLC: unit storefront · story US-SADM-003
pub async fn send(order: &PlacedOrder, audience: Audience) -> laravel::Result<()> {
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
    if !sends(&store, audience.setting()).await? {
        return Ok(());
    }
    let locale = language(&store, audience, &order.locale).await?;
    if let Some((to, letter)) = letter(&order.id, audience, &locale).await? {
        if audience == Audience::Customer
            && letter.order.customer_id == "0"
            && !guest_may_be_written(&to, &order.id).await?
        {
            tracing::warn!(order = %order.id, "no message sent: this address got too many orders of guests");
            return Ok(());
        }
        outbound::to(&store, to.as_str()).await?.send(letter).await?;
    }
    Ok(())
}

/// What became of a message an administrator asked to send again.
///
/// AI-DLC: unit storefront · story US-SADM-003
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resent {
    /// Sent.
    Sent,
    /// The store sends no messages.
    MailOff,
    /// The order has no e-mail address.
    NoAddress,
}

/// Sends the message about order `order_id` to its customer again, in `ordered_in` when known. Only the store's main
/// switch holds it back: the administrator asked for this one.
///
/// # Errors
///
/// Database or mail failures.
///
/// AI-DLC: unit storefront · story US-SADM-003
pub async fn resend(store: &StoreId, order_id: &str, ordered_in: &str) -> laravel::Result<Resent> {
    if !mail_is_on(store).await? {
        return Ok(Resent::MailOff);
    }
    let locale = language(store, Audience::Customer, ordered_in).await?;
    match letter(order_id, Audience::Customer, &locale).await? {
        Some((to, letter)) => {
            outbound::to(store, to.as_str()).await?.send(letter).await?;
            Ok(Resent::Sent)
        }
        None => Ok(Resent::NoAddress),
    }
}
