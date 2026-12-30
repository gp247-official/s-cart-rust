//! The shopper's wish list and comparison list: kept in the session as product ids per store, copied to the database
//! for a signed-in customer, joined as sets when they sign in (ADR-storefront-product-lists).
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-adr ADR-storefront-product-lists

use std::collections::{BTreeMap, BTreeSet};

use gp247_core::kernel::{Locale, StoreId};
use laravel::db;
use laravel::prelude::Session;
use serde::{Deserialize, Serialize};

use super::cart_store::{joined_before, lock, remember_joined, saved_rows, shown_products, write_rows};
use super::settings::StorefrontSettings;
use crate::storefront::domain::product_list::{
    Added, Joined, LIST_VERSION, ListItem, ListKind, ListRule, ProductList, apply_changes, union,
};

/// Why a list change was refused; each maps to a translation key.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    /// The shop switched the list off.
    #[error("the list is switched off")]
    Disabled,
    /// The product is unknown in this store or not shown.
    #[error("the product is not available")]
    UnknownProduct,
    /// The list of this store is full.
    #[error(transparent)]
    Rule(#[from] ListRule),
}

impl ListError {
    /// Translation key of the message shown to the shopper.
    pub fn message_key(self, kind: ListKind) -> &'static str {
        match (self, kind) {
            (Self::Disabled, _) => "cart.list_disabled",
            (Self::UnknownProduct, _) => "cart.item_not_found",
            (Self::Rule(ListRule::Full), ListKind::Wishlist) => "cart.wishlist_full",
            (Self::Rule(ListRule::Full), ListKind::Compare) => "cart.compare_full",
        }
    }
}

/// Whether the shop shows list `kind` (`product_use_button_<list>`).
pub fn enabled(settings: &StorefrontSettings, kind: ListKind) -> bool {
    match kind {
        ListKind::Wishlist => settings.wishlist,
        ListKind::Compare => settings.compare,
    }
}

/// Reads list `kind` of the session; another layout version is dropped.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn load(session: &Session, kind: ListKind) -> ProductList {
    session
        .get::<ProductList>(kind.session_key())
        .filter(|list| list.version == LIST_VERSION)
        .unwrap_or_default()
}

/// Keeps list `kind` in the session.
pub(crate) fn save(session: &Session, kind: ListKind, list: &ProductList) {
    session.put(kind.session_key(), list);
}

/// Both lists of the session.
pub fn load_all(session: &Session) -> BTreeMap<ListKind, ProductList> {
    ListKind::ALL
        .into_iter()
        .map(|kind| (kind, load(session, kind)))
        .collect()
}

/// Whether `product` is shown in `store` in `locale` (switched on, approved, with a text in that language).
async fn shown_here(store: &StoreId, locale: &Locale, product: &str) -> laravel::Result<bool> {
    let (store, lang, id) = (
        store.as_str().to_string(),
        locale.as_str().to_string(),
        product.to_string(),
    );
    let found = db::query!(
        "SELECT COUNT(*) FROM gp247_shop_product p
         WHERE p.id = {id} AND p.store_id = {store} AND p.status = 1 AND p.approve = 1
           AND EXISTS (SELECT 1 FROM gp247_shop_product_description d WHERE d.product_id = p.id AND d.lang = {lang})"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();
    Ok(found > 0)
}

/// Adds `product` to list `kind` of `store`. Stock, price and sale are not checked: shoppers keep products they cannot
/// buy yet.
///
/// # Errors
///
/// [`ListError`] when the change is refused; database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn add(
    session: &Session,
    kind: ListKind,
    store: &StoreId,
    locale: &Locale,
    settings: &StorefrontSettings,
    product: &str,
) -> laravel::Result<Result<Added, ListError>> {
    if !enabled(settings, kind) {
        return Ok(Err(ListError::Disabled));
    }
    let mut list = load(session, kind);
    if list.contains(product, store.as_str()) {
        return Ok(Ok(Added::AlreadyIn));
    }
    if !shown_here(store, locale, product).await? {
        return Ok(Err(ListError::UnknownProduct));
    }
    let item = ListItem {
        product_id: product.to_string(),
        store_id: store.as_str().to_string(),
    };
    match list.add(item, kind.cap()) {
        Ok(added) => {
            save(session, kind, &list);
            Ok(Ok(added))
        }
        Err(rule) => Ok(Err(rule.into())),
    }
}

/// Removes `product` from list `kind` of `store`; a product not there changes nothing.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn remove(session: &Session, kind: ListKind, store: &StoreId, product: &str) {
    let mut list = load(session, kind);
    if list.remove(product, store.as_str()) {
        save(session, kind, &list);
    }
}

/// Empties list `kind` of `store`; the lists of other stores stay.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn clear(session: &Session, kind: ListKind, store: &StoreId) {
    let mut list = load(session, kind);
    if list.clear(store.as_str()) > 0 {
        save(session, kind, &list);
    }
}

/// Products of list `kind` of `store` in the order they were added, after dropping those no longer sold (a product only
/// missing a text in the page language stays: it shows again in another language).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn current_ids(session: &Session, kind: ListKind, store: &StoreId) -> laravel::Result<Vec<String>> {
    let mut list = load(session, kind);
    let ids = list.ids(store.as_str());
    let shown = shown_products(&ids.iter().cloned().collect()).await?;
    if list.retain_products(store.as_str(), &shown) > 0 {
        save(session, kind, &list);
    }
    Ok(list.ids(store.as_str()))
}

/// Products of the store in each list, read from the session: cards mark them without a query.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListMarks {
    /// Products in the wish list.
    pub wishlist: BTreeSet<String>,
    /// Products in the comparison list.
    pub compare: BTreeSet<String>,
}

/// Marks of a page that shows none (the cart).
pub static NO_MARKS: ListMarks = ListMarks {
    wishlist: BTreeSet::new(),
    compare: BTreeSet::new(),
};

impl ListMarks {
    /// How many products list `kind` holds.
    pub fn count(&self, kind: ListKind) -> usize {
        match kind {
            ListKind::Wishlist => self.wishlist.len(),
            ListKind::Compare => self.compare.len(),
        }
    }
}

/// The marks of `store` in the session.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn marks(session: &Session, store: &StoreId) -> ListMarks {
    let ids = |kind| load(session, kind).ids(store.as_str()).into_iter().collect();
    ListMarks {
        wishlist: ids(ListKind::Wishlist),
        compare: ids(ListKind::Compare),
    }
}

/// Content of a saved list row.
#[derive(Debug, Serialize, Deserialize)]
struct Stored {
    version: u32,
    items: Vec<String>,
}

/// Products of `list` by store.
fn by_store(list: &ProductList) -> BTreeMap<&str, Vec<String>> {
    let mut stores: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for item in &list.items {
        stores
            .entry(item.store_id.as_str())
            .or_default()
            .push(item.product_id.clone());
    }
    stores
}

/// Saves to list `kind` of `customer` what this session changed from `before` to `after`, applied to the saved rows
/// read under the customer's lock: products another browser of the customer saved meanwhile stay. Only the rows of
/// stores whose products change are written; an emptied store has none.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn mirror(kind: ListKind, customer: &str, before: &ProductList, after: &ProductList) -> laravel::Result<()> {
    db::transaction(async |_| {
        lock(customer).await?;
        let stored = saved(kind, customer).await?;
        let merged = apply_changes(&stored, before, after, kind.cap());
        let (old, new) = (by_store(&stored), by_store(&merged));
        let mut rows = Vec::new();
        for (store, items) in &new {
            if old.get(store) != Some(items) {
                let content = Stored {
                    version: LIST_VERSION,
                    items: items.clone(),
                };
                rows.push(((*store).to_string(), Some(serde_json::to_string(&content)?)));
            }
        }
        rows.extend(
            old.keys()
                .filter(|store| !new.contains_key(*store))
                .map(|store| ((*store).to_string(), None)),
        );
        Box::pin(write_rows(customer, kind.key(), &rows)).await
    })
    .await
}

/// Saved list `kind` of `customer` over every store; a row of another layout is ignored.
async fn saved(kind: ListKind, customer: &str) -> laravel::Result<ProductList> {
    let mut list = ProductList::default();
    for (row_store, content) in saved_rows(customer, kind.key()).await? {
        match serde_json::from_str::<Stored>(&content) {
            Ok(stored) if stored.version == LIST_VERSION => {
                list.items.extend(stored.items.into_iter().map(|product_id| ListItem {
                    product_id,
                    store_id: row_store.clone(),
                }));
            }
            _ => tracing::warn!(
                customer,
                list = kind.key(),
                "a saved list of another layout was ignored"
            ),
        }
    }
    Ok(list)
}

/// Joins the saved lists of `customer` with `guest`, the lists of the session before signing in, as sets and store by
/// store, and saves the result. Every store is read, as for the cart: a session shared by several stores' domains would
/// otherwise overwrite the saved lists of the stores it did not load. Products no longer sold, or past a list's cap, are
/// left out and counted. The guest lists of `browser` are joined once: a sign-in sent again with the old session does
/// not bring back what was removed since.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn join(
    guest: &BTreeMap<ListKind, ProductList>,
    browser: &str,
    customer: &str,
) -> laravel::Result<BTreeMap<ListKind, Joined>> {
    db::transaction(async |_| {
        lock(customer).await?;
        let has_guest = guest.values().any(|list| !list.items.is_empty());
        let repeat = has_guest && joined_before(browser, customer).await?;
        let mut joined = BTreeMap::new();
        for kind in ListKind::ALL {
            let stored = saved(kind, customer).await?;
            let mut mine = match guest.get(&kind) {
                Some(list) if !repeat => list.clone(),
                _ => ProductList::default(),
            };
            // WHY before joining: products no longer sold must not take places under the cap.
            let mut sold = stored.clone();
            let ids: BTreeSet<String> = sold
                .items
                .iter()
                .chain(&mine.items)
                .map(|item| item.product_id.clone())
                .collect();
            let shown = shown_products(&ids).await?;
            let mut unsold = 0;
            for list in [&mut sold, &mut mine] {
                let before = list.items.len();
                list.items.retain(|item| shown.contains(&item.product_id));
                unsold += before - list.items.len();
            }
            let mut result = union(sold, mine, kind.cap());
            result.left_out += unsold;
            Box::pin(mirror(kind, customer, &stored, &result.list)).await?;
            joined.insert(kind, result);
        }
        if has_guest && !repeat {
            remember_joined(browser, customer).await?;
        }
        Ok(joined)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[(&str, &str)]) -> ProductList {
        ProductList {
            version: LIST_VERSION,
            items: items
                .iter()
                .map(|(p, s)| ListItem {
                    product_id: (*p).into(),
                    store_id: (*s).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn a_list_is_grouped_by_store_in_the_order_added() {
        let products = list(&[("b", "1"), ("x", "2"), ("a", "1")]);
        let grouped = by_store(&products);
        assert_eq!(grouped.get("1"), Some(&vec!["b".to_string(), "a".to_string()]));
        assert_eq!(grouped.get("2"), Some(&vec!["x".to_string()]));
    }

    #[test]
    fn each_refusal_has_its_message() {
        assert_eq!(ListError::Disabled.message_key(ListKind::Compare), "cart.list_disabled");
        assert_eq!(
            ListError::UnknownProduct.message_key(ListKind::Wishlist),
            "cart.item_not_found"
        );
        assert_eq!(
            ListError::Rule(ListRule::Full).message_key(ListKind::Compare),
            "cart.compare_full"
        );
        assert_eq!(
            ListError::Rule(ListRule::Full).message_key(ListKind::Wishlist),
            "cart.wishlist_full"
        );
    }

    #[test]
    fn marks_count_each_list() {
        let marks = ListMarks {
            wishlist: BTreeSet::from(["a".to_string()]),
            compare: BTreeSet::new(),
        };
        assert_eq!(marks.count(ListKind::Wishlist), 1);
        assert_eq!(NO_MARKS.count(ListKind::Compare), 0);
    }
}
