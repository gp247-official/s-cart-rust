//! What the session keeps of a checkout: one draft per store with the answers given so far, and the orders just placed
//! (ADR-storefront-checkout-draft-and-steps decisions 1 and 3). The draft belongs to the lines of the cart it was started
//! with: another cart is another checkout, with another one-time token.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

use std::collections::BTreeMap;

use gp247_core::compat_foundation::application::keyed_mac::keyed_mac;
use gp247_core::kernel::StoreId;
use laravel::prelude::Session;
use serde::{Deserialize, Serialize};

use crate::shop_shipping::domain::rate::RateSnapshot;
use crate::storefront::application::customer_auth::session::{CHECKOUT_SESSION_KEY, RECENT_ORDERS_SESSION_KEY};
use crate::storefront::domain::cart::Cart;

/// Layout version of the drafts; another one is dropped.
const DRAFT_VERSION: u32 = 1;
/// Length of a checkout token.
const TOKEN_LENGTH: usize = 40;
/// Orders just placed that stay open to the browser that placed them.
const RECENT_MAX: usize = 10;
/// Purpose of the mark of a cart.
const LINES: &str = "checkout-lines";

/// The drafts of a session.
#[derive(Serialize, Deserialize)]
struct Drafts {
    version: u32,
    stores: BTreeMap<String, Draft>,
}

/// The answers given so far in one store's checkout.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// One-time token: the order it makes is made once.
    pub token: String,
    /// Mark of the cart lines it was started with.
    pub lines_mark: String,
    /// Currency it was started in.
    pub currency: String,
    /// Name, contact and address columns, checked; empty until the address step is answered.
    pub header: BTreeMap<String, Option<String>>,
    /// Address of the book it came from.
    #[serde(default)]
    pub address_from: Option<String>,
    /// Keep the address in the customer's book once ordered.
    #[serde(default)]
    pub save_address: bool,
    /// Comment.
    #[serde(default)]
    pub comment: String,
    /// Chosen delivery, as quoted.
    #[serde(default)]
    pub rate: Option<RateSnapshot>,
    /// Chosen payment method.
    #[serde(default)]
    pub payment: Option<String>,
    /// The `begin_checkout` event was reported.
    #[serde(default)]
    pub begun: bool,
}

impl std::fmt::Debug for Draft {
    /// Prints no answer: most are personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Draft").finish_non_exhaustive()
    }
}

impl Draft {
    /// Whether the address step is answered.
    pub fn has_address(&self) -> bool {
        self.header.values().any(Option::is_some)
    }

    /// The address block of the header as text columns, `address_meta` included.
    pub fn address_block(&self) -> BTreeMap<String, String> {
        self.header
            .iter()
            .filter_map(|(name, value)| value.clone().map(|value| (name.clone(), value)))
            .collect()
    }
}

/// Mark of the lines `cart` holds for `store`: what they are and how many, not what they cost.
///
/// # Errors
///
/// No valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub fn lines_mark(cart: &Cart, store: &StoreId) -> laravel::Result<String> {
    let lines: Vec<String> = cart
        .lines
        .iter()
        .filter(|(_, line)| line.store_id == store.as_str())
        .map(|(key, line)| format!("{key}={}", line.qty.normalized()))
        .collect();
    let mut parts = vec![store.as_str()];
    parts.extend(lines.iter().map(String::as_str));
    keyed_mac(LINES, &parts)
}

/// The drafts of `session`.
fn drafts(session: &Session) -> Drafts {
    session
        .get::<Drafts>(CHECKOUT_SESSION_KEY)
        .filter(|drafts| drafts.version == DRAFT_VERSION)
        .unwrap_or(Drafts {
            version: DRAFT_VERSION,
            stores: BTreeMap::new(),
        })
}

/// The draft of `store` as it is kept, whatever the cart holds now.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub fn kept(session: &Session, store: &StoreId) -> Option<Draft> {
    drafts(session).stores.remove(store.as_str())
}

/// The draft of `store` for a cart marked `mark` in `currency`. Another cart starts a new checkout: the answers about the
/// person stay, the token is new and the delivery, quoted for other goods, is asked again; so is it in another currency.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub fn current(session: &Session, store: &StoreId, mark: &str, currency: &str) -> Draft {
    let mut draft = kept(session, store).unwrap_or_default();
    let mut changed = false;
    if draft.token.len() != TOKEN_LENGTH || draft.lines_mark != mark {
        draft.token = laravel::str::random(TOKEN_LENGTH);
        draft.lines_mark = mark.to_string();
        draft.begun = false;
        draft.rate = None;
        changed = true;
    }
    if draft.currency != currency {
        draft.currency = currency.to_string();
        draft.rate = None;
        changed = true;
    }
    if changed {
        keep(session, store, &draft);
    }
    draft
}

/// Keeps `draft` for `store`.
///
/// AI-DLC: unit storefront · story US-LW-006
pub fn keep(session: &Session, store: &StoreId, draft: &Draft) {
    let mut drafts = drafts(session);
    drafts.stores.insert(store.as_str().to_string(), draft.clone());
    session.put(CHECKOUT_SESSION_KEY, drafts);
}

/// Forgets the checkout of `store`.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub fn forget(session: &Session, store: &StoreId) {
    let mut drafts = drafts(session);
    if drafts.stores.remove(store.as_str()).is_some() {
        session.put(CHECKOUT_SESSION_KEY, drafts);
    }
}

/// An order just placed in this browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Recent {
    id: String,
    token: String,
}

/// Remembers that `token` made order `id`, so this browser may open it again.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub fn remember_order(session: &Session, id: &str, token: &str) {
    let mut recent: Vec<Recent> = session.get(RECENT_ORDERS_SESSION_KEY).unwrap_or_default();
    recent.retain(|order| order.id != id);
    recent.insert(
        0,
        Recent {
            id: id.to_string(),
            token: token.to_string(),
        },
    );
    recent.truncate(RECENT_MAX);
    session.put(RECENT_ORDERS_SESSION_KEY, recent);
}

/// The order this browser made with `token`.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub fn order_made_with(session: &Session, token: &str) -> Option<String> {
    session
        .get::<Vec<Recent>>(RECENT_ORDERS_SESSION_KEY)?
        .into_iter()
        .find(|order| order.token == token)
        .map(|order| order.id)
}

/// Whether this browser placed order `id` lately.
///
/// AI-DLC: unit storefront · story US-LW-006
pub fn placed_here(session: &Session, id: &str) -> bool {
    session
        .get::<Vec<Recent>>(RECENT_ORDERS_SESSION_KEY)
        .is_some_and(|recent| recent.iter().any(|order| order.id == id))
}
