//! The lists of a signed-in customer in the database (`gp247_shop_shoppingcart`): copies of the session's cart, wish
//! list and comparison list, one row per customer, list (`instance`) and store, so they outlive the session and follow
//! the customer to another browser. The session stays the one that is read (ADR-storefront-customer-cart-mirror,
//! ADR-storefront-product-lists).
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-adr ADR-storefront-customer-cart-mirror
// @aidlc-adr ADR-storefront-product-lists

use std::collections::{BTreeMap, BTreeSet};

use gp247_core::compat_foundation::application::keyed_mac::keyed_mac;
use laravel::db::TransactionOutcome;
use laravel::prelude::ToSpan;
use laravel::{cache, db, task};
use serde::{Deserialize, Serialize};

use crate::storefront::domain::cart::{CART_VERSION, Cart, CartLine, Joined, merge};

/// The shopping list; the wish and comparison lists are the instances named by `ListKind::key`.
pub const CART_INSTANCE: &str = "default";

/// Purpose of the key remembering that a guest's lists were joined.
const JOINED: &str = "customer-cart-joined";
/// Minutes that is remembered: longer than any request of the same click lasts.
const JOINED_MINUTES: i64 = 10;

/// Content of a cart row.
#[derive(Debug, Serialize, Deserialize)]
struct Stored {
    version: u32,
    lines: BTreeMap<String, CartLine>,
}

/// The lines of `cart` by store.
fn by_store(cart: &Cart) -> BTreeMap<&str, BTreeMap<String, CartLine>> {
    let mut stores: BTreeMap<&str, BTreeMap<String, CartLine>> = BTreeMap::new();
    for (key, line) in &cart.lines {
        stores
            .entry(line.store_id.as_str())
            .or_default()
            .insert(key.clone(), line.clone());
    }
    stores
}

/// Writes rows of list `instance` of `customer`: each store with its new content, or none for an emptied store. Waits
/// for a sign-in of the same customer joining lists, so neither overwrites the other. Nothing is written for a customer
/// deleted meanwhile.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn write_rows(customer: &str, instance: &str, rows: &[(String, Option<String>)]) -> laravel::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    db::transaction(async |_| {
        lock(customer).await?;
        for (store, content) in rows {
            match content {
                None => {
                    db::query!(
                        "DELETE FROM gp247_shop_shoppingcart
                         WHERE identifier = {customer}::text AND instance = {instance}::text AND store_id = {store}::text"
                    )
                    .delete()
                    .await?;
                }
                Some(content) => {
                    db::query!(
                        "INSERT INTO gp247_shop_shoppingcart (identifier, instance, content, store_id, created_at, updated_at)
                         SELECT id, {instance}::text, {content}::text, {store}::text,
                                (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0)
                         FROM gp247_shop_customer WHERE id = {customer}::text
                         ON CONFLICT (identifier, instance, store_id)
                         DO UPDATE SET content = EXCLUDED.content, updated_at = EXCLUDED.updated_at"
                    )
                    .insert()
                    .await?;
                }
            }
        }
        Ok(())
    })
    .await
}

/// Rows of list `instance` of `customer` as `(store, content)`, by store.
///
/// # Errors
///
/// Database failures.
pub async fn saved_rows(customer: &str, instance: &str) -> laravel::Result<Vec<(String, String)>> {
    db::query!(
        "SELECT store_id, content FROM gp247_shop_shoppingcart
         WHERE identifier = {customer}::text AND instance = {instance}::text ORDER BY store_id"
    )
    .select_as()
    .await
}

/// Carries what changed from `before` to `after` over to the saved cart of `customer`, line by line: what an application of the
/// customer put there or ordered meanwhile stays as it is. A store whose cart is empty then has no row. Other stores are left alone —
/// each domain has a session of its own, which knows nothing of the others.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn mirror(customer: &str, before: &Cart, after: &Cart) -> laravel::Result<()> {
    let (old, new) = (by_store(before), by_store(after));
    let changed: BTreeSet<&str> = old
        .keys()
        .chain(new.keys())
        .copied()
        .filter(|store| old.get(store) != new.get(store))
        .collect();
    if changed.is_empty() {
        return Ok(());
    }
    let nothing = BTreeMap::new();
    db::transaction(async |_| {
        lock(customer).await?;
        let mut kept: BTreeMap<String, String> = saved_rows(customer, CART_INSTANCE).await?.into_iter().collect();
        let mut rows = Vec::with_capacity(changed.len());
        for store in &changed {
            let (was, is) = (old.get(store).unwrap_or(&nothing), new.get(store).unwrap_or(&nothing));
            let mut lines = kept
                .remove(*store)
                .and_then(|content| lines_of(&content))
                .unwrap_or_default();
            lines.retain(|key, _| is.contains_key(key) || !was.contains_key(key));
            for (key, line) in is {
                if was.get(key) != Some(line) {
                    lines.insert(key.clone(), line.clone());
                }
            }
            let content = if lines.is_empty() {
                None
            } else {
                let version = CART_VERSION;
                Some(serde_json::to_string(&Stored { version, lines })?)
            };
            rows.push(((*store).to_owned(), content));
        }
        write_rows(customer, CART_INSTANCE, &rows).await
    })
    .await
}

/// The lines of a saved cart; `None` for one of another layout.
fn lines_of(content: &str) -> Option<BTreeMap<String, CartLine>> {
    serde_json::from_str::<Stored>(content)
        .ok()
        .filter(|stored| stored.version == CART_VERSION)
        .map(|stored| stored.lines)
}

/// Takes the lock on the saved lists of `customer` until the transaction ends.
///
/// # Errors
///
/// Database failures.
pub async fn lock(customer: &str) -> laravel::Result<()> {
    db::query!("SELECT pg_advisory_xact_lock(hashtextextended('gp247-cart:' || {customer}::text, 0))")
        .select()
        .await?;
    Ok(())
}

/// The saved cart of `customer` over every store; a row of another layout is ignored.
async fn saved(customer: &str) -> laravel::Result<Cart> {
    let mut cart = Cart::default();
    for (_, content) in saved_rows(customer, CART_INSTANCE).await? {
        match lines_of(&content) {
            Some(lines) => cart.lines.extend(lines),
            None => tracing::warn!(customer, "a saved cart of another layout was ignored"),
        }
    }
    Ok(cart)
}

/// Products among `ids` still shown.
///
/// # Errors
///
/// Database failures.
pub async fn shown_products(ids: &BTreeSet<String>) -> laravel::Result<BTreeSet<String>> {
    if ids.is_empty() {
        return Ok(BTreeSet::new());
    }
    let ids: Vec<String> = ids.iter().cloned().collect();
    let rows: Vec<(String,)> =
        db::query!("SELECT id FROM gp247_shop_product WHERE id IN ({...ids}) AND status = 1 AND approve = 1")
            .select_as()
            .await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

/// Cache key remembering that the guest lists of `browser` were joined into those of `customer`.
fn joined_key(browser: &str, customer: &str) -> laravel::Result<String> {
    Ok(format!(
        "gp247-cart-joined:{}",
        keyed_mac(JOINED, &[customer, browser])?
    ))
}

/// Whether the guest lists of `browser` were joined into those of `customer` already: a sign-in pressed twice, or sent
/// again with the old session, must not bring them back.
///
/// # Errors
///
/// Cache failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn joined_before(browser: &str, customer: &str) -> laravel::Result<bool> {
    cache::has(&joined_key(browser, customer)?).await
}

/// Remembers that the guest lists of `browser` were joined into those of `customer`, and forgets it again when the
/// transaction rolls back.
///
/// # Errors
///
/// Cache failures; no valid `APP_KEY`.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn remember_joined(browser: &str, customer: &str) -> laravel::Result<()> {
    let key = joined_key(browser, customer)?;
    // WHY now and not after the commit: a sign-in pressed twice waits on the customer's lock and must see the mark as
    // soon as the lock is released. The cache does not roll back with the database, so a rolled-back join takes it away
    // again; otherwise the guest's lists would be dropped at the next attempt.
    cache::put(&key, true, JOINED_MINUTES.minutes()).await?;
    if let Some(observer) = db::observe_transaction() {
        task::background(async move {
            if matches!(observer.wait().await, TransactionOutcome::RolledBack) {
                cache::forget(&key).await?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Joins the saved cart of `customer` with `guest`, what they put in the cart before signing in (the same line adds
/// up), and saves the result. Lines no longer sold, or with a quantity no cart accepts, are left out and counted.
/// `browser` is the id the session had as a guest: its cart is joined once, so a sign-in button pressed twice does not
/// add it twice.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn join(guest: &Cart, browser: &str, customer: &str) -> laravel::Result<Joined> {
    db::transaction(async |_| {
        lock(customer).await?;
        let stored = saved(customer).await?;
        let guest = if !guest.lines.is_empty() && joined_before(browser, customer).await? {
            Cart::default()
        } else {
            guest.clone()
        };
        let added = !guest.lines.is_empty();
        let mut joined = merge(stored.clone(), guest);
        let products: BTreeSet<String> = joined.cart.lines.values().map(|line| line.product_id.clone()).collect();
        let shown = shown_products(&products).await?;
        let before = joined.cart.lines.len();
        joined.cart.lines.retain(|_, line| shown.contains(&line.product_id));
        joined.left_out += before - joined.cart.lines.len();
        Box::pin(mirror(customer, &stored, &joined.cart)).await?;
        if added {
            remember_joined(browser, customer).await?;
        }
        Ok(joined)
    })
    .await
}
