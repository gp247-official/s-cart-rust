//! The cart and the checkout of an application's shopper, kept in `gp247_shop_shoppingcart` between two requests: one row for the
//! cart, which the site shares for a customer, and one for the answers given in the checkout. A change is written only when what
//! it changes still says what was read, so two devices never overwrite each other unseen.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-cart-view
// @aidlc-story US-api-commerce-guest-cart-token
// @aidlc-story US-api-commerce-cart-merge-on-login

use std::sync::{Mutex, MutexGuard, PoisonError};

use gp247_core::kernel::StoreId;
use laravel::db;
use serde_json::{Map, Value};

use super::owner::{CartOwner, GUEST};
use crate::shop_shipping::application::rate_service::QUOTE_TOKEN_KEY;
use crate::storefront::application::cart::{self, CART_SESSION_KEY};
use crate::storefront::application::cart_store::{self, CART_INSTANCE};
use crate::storefront::application::customer_auth::session::CHECKOUT_SESSION_KEY;
use crate::storefront::application::visit::Visit;
use crate::storefront::domain::cart::{CART_VERSION, Cart};

/// The answers of a checkout through the API.
const CHECKOUT_INSTANCE: &str = "api_checkout";
/// Days without a change after which a guest's cart, and the answers of any checkout, are gone.
const DAYS: i64 = 30;
/// Seconds of a day.
const DAY: i64 = 24 * 60 * 60;
/// Most lines an application may put in a cart.
pub const MAX_LINES: usize = 100;
/// Key of the total last told to the shopper.
pub const SHOWN_TOTAL: &str = "api.shown_total";
/// What is kept of a checkout; anything else a service notes ends with the request.
const CHECKOUT_KEYS: [&str; 3] = [CHECKOUT_SESSION_KEY, QUOTE_TOKEN_KEY, SHOWN_TOTAL];

/// The rows changed since they were read: read them again, then try again.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conflict;

/// The cart and checkout of one owner, in the memory of one request.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
pub struct ApiVisit {
    owner: Option<CartOwner>,
    store: StoreId,
    /// Content of the cart row, as read.
    cart: Option<String>,
    /// Content of the checkout row, as read.
    checkout: Option<String>,
    values: Mutex<Map<String, Value>>,
}

impl Visit for ApiVisit {
    fn value(&self, key: &str) -> Option<Value> {
        self.values().get(key).cloned()
    }

    fn keep(&self, key: &str, value: Value) {
        self.values().insert(key.to_owned(), value);
    }
}

/// Unix time before which a row is out of date.
fn expired_before() -> i64 {
    laravel::now().timestamp().as_second() - DAYS * DAY
}

/// The row `instance` of `identifier` in `store`, unless it is out of date.
async fn row(identifier: &str, instance: &str, store: &StoreId) -> laravel::Result<Option<String>> {
    let (store, oldest) = (store.as_str(), expired_before());
    // WHY the cart of a customer never expires: the site keeps it for them as well.
    db::query!(
        "SELECT content FROM gp247_shop_shoppingcart
         WHERE identifier = {identifier} AND instance = {instance} AND store_id = {store}
           AND (updated_at >= to_timestamp({oldest}) AT TIME ZONE 'UTC'
                OR (instance = {CART_INSTANCE} AND identifier NOT LIKE 'guest:%'))"
    )
    .scalar::<String>()
    .await
}

/// Writes the row `instance` of `owner` in `store`, or removes it. Nothing is written for a customer deleted meanwhile.
async fn write(owner: &CartOwner, instance: &str, store: &StoreId, content: Option<&str>) -> laravel::Result<()> {
    let (identifier, store, now) = (
        owner.identifier(),
        store.as_str(),
        laravel::now().timestamp().as_second(),
    );
    let Some(content) = content else {
        db::query!(
            "DELETE FROM gp247_shop_shoppingcart
             WHERE identifier = {identifier} AND instance = {instance} AND store_id = {store}"
        )
        .delete()
        .await?;
        return Ok(());
    };
    let guest = owner.is_guest();
    db::query!(
        "INSERT INTO gp247_shop_shoppingcart (identifier, instance, content, store_id, created_at, updated_at)
         SELECT {identifier}::text, {instance}::text, {content}::text, {store}::text,
                to_timestamp({now}) AT TIME ZONE 'UTC', to_timestamp({now}) AT TIME ZONE 'UTC'
         WHERE {guest} OR EXISTS (SELECT 1 FROM gp247_shop_customer WHERE id = {identifier})
         ON CONFLICT (identifier, instance, store_id)
         DO UPDATE SET content = EXCLUDED.content, updated_at = EXCLUDED.updated_at"
    )
    .insert()
    .await?;
    Ok(())
}

/// The cart `content` holds; one of another layout is empty.
fn cart_of(content: Option<&str>) -> Cart {
    content
        .and_then(|content| serde_json::from_str::<Cart>(content).ok())
        .filter(|cart| cart.version == CART_VERSION)
        .unwrap_or_default()
}

impl ApiVisit {
    /// Reads what `owner` keeps in `store`. A guest whose token opens nothing is nobody yet: they get a new token with the first
    /// thing they put in a cart.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-guest-cart-token
    pub async fn open(owner: Option<CartOwner>, store: &StoreId) -> laravel::Result<Self> {
        let mut visit = Self {
            owner,
            store: store.clone(),
            cart: None,
            checkout: None,
            values: Mutex::default(),
        };
        let Some(owner) = &visit.owner else {
            return Ok(visit);
        };
        let id = owner.identifier();
        visit.cart = row(&id, CART_INSTANCE, store).await?;
        if visit.cart.is_none() && owner.is_guest() {
            visit.owner = None;
            return Ok(visit);
        }
        visit.checkout = row(&id, CHECKOUT_INSTANCE, store).await?;
        let mut values = answers_of(visit.checkout.as_deref());
        values.insert(
            CART_SESSION_KEY.into(),
            serde_json::to_value(cart_of(visit.cart.as_deref()))?,
        );
        visit.values = Mutex::new(values);
        Ok(visit)
    }

    fn values(&self) -> MutexGuard<'_, Map<String, Value>> {
        // WHY not fail: a poisoned lock only means a panic elsewhere; the values are still values.
        self.values.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The owner; `None` for a guest without a cart.
    pub const fn owner(&self) -> Option<&CartOwner> {
        self.owner.as_ref()
    }

    /// The answers of the checkout as they should be now.
    fn answers_now(&self) -> Map<String, Value> {
        let mut values = self.values().clone();
        values.retain(|key, _| CHECKOUT_KEYS.contains(&key.as_str()));
        values
    }

    /// Writes what changed. Returns the token of a guest who started a cart with this request: it is told once.
    ///
    /// # Errors
    ///
    /// Outer: database failures. Inner: [`Conflict`], and nothing is written.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-guest-cart-token
    pub async fn save(&mut self) -> laravel::Result<Result<Option<String>, Conflict>> {
        self.write_back(self.answers_now(), false).await
    }

    /// Writes what changed while the cart is still the one that was read, whether this request changed it or not: what is about to be
    /// ordered is what is in it.
    ///
    /// # Errors
    ///
    /// As [`Self::save`].
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-place-order
    pub async fn save_unmoved(&mut self) -> laravel::Result<Result<Option<String>, Conflict>> {
        self.write_back(self.answers_now(), true).await
    }

    /// Writes what a request that only reads noted. A checkout nobody answered yet is not begun by looking at it, so the first answer
    /// never meets a conflict with that look.
    ///
    /// # Errors
    ///
    /// As [`Self::save`].
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-checkout-totals
    pub async fn note(&mut self) -> laravel::Result<Result<Option<String>, Conflict>> {
        let mut answers = self.answers_now();
        if !answers_of(self.checkout.as_deref()).contains_key(CHECKOUT_SESSION_KEY) {
            answers.remove(CHECKOUT_SESSION_KEY);
        }
        self.write_back(answers, false).await
    }

    async fn write_back(
        &mut self,
        answers: Map<String, Value>,
        unmoved: bool,
    ) -> laravel::Result<Result<Option<String>, Conflict>> {
        let cart = cart::load(self);
        let (owner, token) = match &self.owner {
            Some(owner) => (owner.clone(), None),
            None if cart.lines.is_empty() => return Ok(Ok(None)),
            None => {
                let (owner, token) = CartOwner::new_guest();
                (owner, Some(token))
            }
        };
        let new_cart = if cart == cart_of(self.cart.as_deref()) {
            None
        } else if cart.lines.is_empty() && !owner.is_guest() {
            Some(None)
        } else {
            // WHY a guest's empty cart stays: its token still names the order they just placed from it.
            Some(Some(serde_json::to_string(&cart)?))
        };
        let read = answers_of(self.checkout.as_deref());
        if new_cart.is_none() && answers == read && !unmoved {
            return Ok(Ok(None));
        }
        let (id, store, was) = (owner.identifier(), self.store.clone(), self.cart.clone());
        let written = db::transaction(async |_| {
            cart_store::lock(&id).await?;
            if (new_cart.is_some() || unmoved) && row(&id, CART_INSTANCE, &store).await? != was {
                return Ok(None);
            }
            let stored = row(&id, CHECKOUT_INSTANCE, &store).await?;
            let Some(answers) = reconciled(&read, &answers, answers_of(stored.as_deref())) else {
                return Ok(None);
            };
            if let Some(content) = &new_cart {
                write(&owner, CART_INSTANCE, &store, content.as_deref()).await?;
            }
            let content = (!answers.is_empty()).then(|| Value::Object(answers.clone()).to_string());
            if content != stored {
                write(&owner, CHECKOUT_INSTANCE, &store, content.as_deref()).await?;
            }
            Ok(Some((answers, content)))
        })
        .await?;
        let Some((answers, content)) = written else {
            return Ok(Err(Conflict));
        };
        if let Some(cart) = new_cart {
            self.cart = cart;
        }
        self.checkout = content;
        // WHY: what another request answered meanwhile must not look like a change of this one the next time.
        self.values().extend(answers);
        self.owner = Some(owner);
        Ok(Ok(token))
    }
}

/// The answers `content` holds.
fn answers_of(content: Option<&str>) -> Map<String, Value> {
    let mut answers: Map<String, Value> = content
        .and_then(|content| serde_json::from_str(content).ok())
        .unwrap_or_default();
    answers.retain(|key, _| CHECKOUT_KEYS.contains(&key.as_str()));
    answers
}

/// `stored` with what changed from `read` to `now`; `None` when somebody else changed the same answer meanwhile. WHY by answer:
/// reading the totals notes what was told, which must not stand in the way of an answer given in the same moment.
fn reconciled(
    read: &Map<String, Value>,
    now: &Map<String, Value>,
    mut stored: Map<String, Value>,
) -> Option<Map<String, Value>> {
    for key in CHECKOUT_KEYS {
        let (was, is, there) = (read.get(key), now.get(key), stored.get(key));
        if is == was || there == is {
            continue;
        }
        if there != was {
            return None;
        }
        match is {
            Some(is) => stored.insert(key.to_owned(), is.clone()),
            None => stored.remove(key),
        };
    }
    Some(stored)
}

/// What became of a guest's cart when they signed in.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-merge-on-login
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct CartMerge {
    /// Lines of the guest's cart.
    pub merged: usize,
    /// Lines left out: no room, or no longer sold.
    pub dropped: usize,
}

/// Puts what the guest holding `token` has in their cart in `store` into the cart of `customer`, with the rule of the site's own
/// sign-in, and ends the guest's cart. `None` when there is nothing to put.
///
/// # Errors
///
/// Database or cache failures; both carts are then as they were.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-merge-on-login
pub async fn join_guest(token: &str, customer: &str, store: &StoreId) -> laravel::Result<Option<CartMerge>> {
    let Some(guest) = CartOwner::guest(token) else {
        return Ok(None);
    };
    let id = guest.identifier();
    db::transaction(async |_| {
        cart_store::lock(&id).await?;
        let Some(content) = row(&id, CART_INSTANCE, store).await? else {
            return Ok(None);
        };
        let mut guest_cart = cart_of(Some(&content));
        let brought: Vec<String> = guest_cart.lines.keys().cloned().collect();
        cart_store::lock(customer).await?;
        let saved = cart_of(row(customer, CART_INSTANCE, store).await?.as_deref());
        let products = saved.lines.values().map(|line| line.product_id.clone()).collect();
        let sold = cart_store::shown_products(&products).await?;
        // WHY only the guest's lines give way: what the customer saved before is never lost by signing in.
        let taken = saved.lines.values().filter(|line| sold.contains(&line.product_id));
        let mut room = MAX_LINES.saturating_sub(taken.count());
        guest_cart.lines.retain(|key, _| {
            let adds_up = saved.lines.contains_key(key);
            let fits = adds_up || room > 0;
            if fits && !adds_up {
                room -= 1;
            }
            fits
        });
        let joined = Box::pin(cart_store::join(&guest_cart, &id, customer)).await?;
        for instance in [CART_INSTANCE, CHECKOUT_INSTANCE] {
            write(&guest, instance, store, None).await?;
        }
        let dropped = brought
            .iter()
            .filter(|key| !joined.cart.lines.contains_key(*key))
            .count();
        Ok((!brought.is_empty()).then_some(CartMerge {
            merged: brought.len(),
            dropped,
        }))
    })
    .await
}

/// Removes the carts of guests, and the answers of checkouts, nobody touched for 30 days. Returns how many rows went.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-guest-cart-token
pub async fn sweep() -> laravel::Result<u64> {
    let (oldest, guests) = (expired_before(), format!("{GUEST}%"));
    db::query!(
        "DELETE FROM gp247_shop_shoppingcart
         WHERE updated_at < to_timestamp({oldest}) AT TIME ZONE 'UTC'
           AND (identifier LIKE {guests} OR instance = {CHECKOUT_INSTANCE})"
    )
    .delete()
    .await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn answers(draft: Option<&str>, shown: Option<&str>) -> Map<String, Value> {
        [(CHECKOUT_SESSION_KEY, draft), (SHOWN_TOTAL, shown)]
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_owned(), json!(value?))))
            .collect()
    }

    #[test]
    fn two_requests_meet_only_when_they_change_the_same_answer() {
        let read = answers(Some("a"), Some("5 USD"));
        let told = answers(Some("a"), Some("8 USD"));
        let stored = answers(Some("b"), Some("5 USD"));
        assert_eq!(
            reconciled(&read, &told, stored.clone()),
            Some(answers(Some("b"), Some("8 USD")))
        );
        let other = answers(Some("c"), Some("5 USD"));
        assert_eq!(reconciled(&read, &other, stored.clone()), None);
        assert_eq!(reconciled(&read, &stored, stored.clone()), Some(stored));
        assert_eq!(
            reconciled(&read, &answers(None, Some("5 USD")), read.clone()),
            Some(answers(None, Some("5 USD")))
        );
    }
}
