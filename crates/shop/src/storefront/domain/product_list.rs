//! The shopper's wish list and comparison list: which products, in the order they were added — no quantity, no
//! options (ADR-storefront-product-lists). Lists are kept per store, each with a cap.
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-adr ADR-storefront-product-lists

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Version of the session layout; a list of another version is dropped.
pub const LIST_VERSION: u32 = 1;

/// The two lists a shopper keeps besides the cart.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ListKind {
    /// Products the shopper likes (S08).
    Wishlist,
    /// Products the shopper compares side by side (S09).
    Compare,
}

impl ListKind {
    /// Both lists.
    pub const ALL: [Self; 2] = [Self::Wishlist, Self::Compare];

    /// Name of the list: the `instance` of its saved rows, the start of its route names and data map keys.
    pub fn key(self) -> &'static str {
        match self {
            Self::Wishlist => "wishlist",
            Self::Compare => "compare",
        }
    }

    /// Session key of the list.
    pub fn session_key(self) -> &'static str {
        match self {
            Self::Wishlist => "gp247_wishlist",
            Self::Compare => "gp247_compare",
        }
    }

    /// Most products the list holds in one store: a comparison table stays readable, a wish list stays a list.
    pub fn cap(self) -> usize {
        match self {
            Self::Wishlist => 200,
            Self::Compare => 4,
        }
    }

    /// The list named `key`.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }
}

/// One product of a list.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListItem {
    /// Product id.
    pub product_id: String,
    /// Store of the product.
    pub store_id: String,
}

/// What adding a product did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    /// The product is now in the list.
    Added,
    /// The product was in the list already; nothing changed.
    AlreadyIn,
}

/// Why a list refused a product.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ListRule {
    /// The list of this store holds its most products.
    #[error("the list is full")]
    Full,
}

/// A list as the session keeps it.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductList {
    /// Layout version.
    pub version: u32,
    /// Products in the order they were added.
    pub items: Vec<ListItem>,
}

impl Default for ProductList {
    fn default() -> Self {
        Self {
            version: LIST_VERSION,
            items: Vec::new(),
        }
    }
}

impl ProductList {
    /// Adds `item` unless it is there already; a store holding `cap` products takes no more.
    ///
    /// # Errors
    ///
    /// [`ListRule::Full`] when the store's list is full and the product is not in it.
    ///
    /// AI-DLC: unit storefront · story US-LW-004
    pub fn add(&mut self, item: ListItem, cap: usize) -> Result<Added, ListRule> {
        if self.contains(&item.product_id, &item.store_id) {
            return Ok(Added::AlreadyIn);
        }
        if self.count(&item.store_id) >= cap {
            return Err(ListRule::Full);
        }
        self.items.push(item);
        Ok(Added::Added)
    }

    /// Removes `product` of `store`; returns whether it was there.
    pub fn remove(&mut self, product: &str, store: &str) -> bool {
        let before = self.items.len();
        self.items
            .retain(|item| !(item.product_id == product && item.store_id == store));
        self.items.len() != before
    }

    /// Empties the list of `store`; the lists of other stores stay. Returns how many products went.
    pub fn clear(&mut self, store: &str) -> usize {
        let before = self.items.len();
        self.items.retain(|item| item.store_id != store);
        before - self.items.len()
    }

    /// Keeps of `store` only the products in `kept`; returns how many went.
    pub fn retain_products(&mut self, store: &str, kept: &BTreeSet<String>) -> usize {
        let before = self.items.len();
        self.items
            .retain(|item| item.store_id != store || kept.contains(&item.product_id));
        before - self.items.len()
    }

    /// Products of `store` in the order they were added.
    pub fn ids(&self, store: &str) -> Vec<String> {
        self.items
            .iter()
            .filter(|item| item.store_id == store)
            .map(|item| item.product_id.clone())
            .collect()
    }

    /// How many products of `store` the list holds.
    pub fn count(&self, store: &str) -> usize {
        self.items.iter().filter(|item| item.store_id == store).count()
    }

    /// Whether `product` of `store` is in the list.
    pub fn contains(&self, product: &str, store: &str) -> bool {
        self.items
            .iter()
            .any(|item| item.product_id == product && item.store_id == store)
    }
}

/// A saved list joined with the one of the session.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joined {
    /// The joined list.
    pub list: ProductList,
    /// Products left out because a store's list was full.
    pub left_out: usize,
}

/// Joins a saved list with the one of the session as sets: the saved products first, then those of the session not
/// among them. Past the cap of a store, the last ones are left out and counted.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn union(saved: ProductList, session: ProductList, cap: usize) -> Joined {
    let mut joined = Joined {
        list: ProductList::default(),
        left_out: 0,
    };
    for item in saved.items.into_iter().chain(session.items) {
        if joined.list.add(item, cap) == Err(ListRule::Full) {
            joined.left_out += 1;
        }
    }
    joined
}

/// Applies to `saved` what a session changed, from `before` to `after`: products it removed go, products it added come
/// last (within the cap). Products another browser saved meanwhile stay, so two browsers of one customer do not undo
/// each other's changes.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn apply_changes(saved: &ProductList, before: &ProductList, after: &ProductList, cap: usize) -> ProductList {
    let mut merged = saved.clone();
    for item in &before.items {
        if !after.contains(&item.product_id, &item.store_id) {
            merged.remove(&item.product_id, &item.store_id);
        }
    }
    for item in &after.items {
        if !before.contains(&item.product_id, &item.store_id) {
            match merged.add(item.clone(), cap) {
                // WHY no error: a list another browser filled meanwhile keeps its products; this one is not saved.
                Ok(_) | Err(ListRule::Full) => {}
            }
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(product: &str, store: &str) -> ListItem {
        ListItem {
            product_id: product.into(),
            store_id: store.into(),
        }
    }

    fn list(items: &[(&str, &str)]) -> ProductList {
        ProductList {
            version: LIST_VERSION,
            items: items.iter().map(|(p, s)| item(p, s)).collect(),
        }
    }

    #[test]
    fn each_list_has_its_name_session_key_and_cap() {
        assert_eq!(ListKind::Wishlist.key(), "wishlist");
        assert_eq!(ListKind::Compare.session_key(), "gp247_compare");
        assert_eq!(ListKind::Compare.cap(), 4);
        assert_eq!(ListKind::Wishlist.cap(), 200);
        assert_eq!(ListKind::from_key("compare"), Some(ListKind::Compare));
        assert_eq!(ListKind::from_key("default"), None);
    }

    #[test]
    fn a_product_is_added_once_and_keeps_its_place() {
        let mut list = ProductList::default();
        assert_eq!(list.add(item("a", "1"), 4), Ok(Added::Added));
        assert_eq!(list.add(item("b", "1"), 4), Ok(Added::Added));
        assert_eq!(list.add(item("a", "1"), 4), Ok(Added::AlreadyIn));
        assert_eq!(list.ids("1"), vec!["a", "b"]);
    }

    #[test]
    fn a_full_store_refuses_new_products_but_not_one_it_has() {
        let mut list = list(&[("a", "1"), ("b", "1")]);
        assert_eq!(list.add(item("c", "1"), 2), Err(ListRule::Full));
        assert_eq!(list.add(item("a", "1"), 2), Ok(Added::AlreadyIn));
        assert_eq!(
            list.add(item("c", "2"), 2),
            Ok(Added::Added),
            "the cap counts per store"
        );
    }

    #[test]
    fn removing_and_clearing_touch_only_the_store_asked() {
        let mut list = list(&[("a", "1"), ("a", "2"), ("b", "1")]);
        assert!(list.remove("a", "1"));
        assert!(!list.remove("a", "1"));
        assert!(list.contains("a", "2"));
        assert_eq!(list.clear("1"), 1);
        assert_eq!(list.ids("2"), vec!["a"]);
        assert_eq!(list.count("1"), 0);
    }

    #[test]
    fn products_no_longer_sold_are_dropped_from_their_store_only() {
        let mut list = list(&[("a", "1"), ("b", "1"), ("b", "2")]);
        let kept = BTreeSet::from(["a".to_string()]);
        assert_eq!(list.retain_products("1", &kept), 1);
        assert_eq!(list.ids("1"), vec!["a"]);
        assert_eq!(list.ids("2"), vec!["b"]);
    }

    #[test]
    fn joining_puts_saved_products_first_and_adds_none_twice() {
        let joined = union(list(&[("a", "1"), ("b", "1")]), list(&[("c", "1"), ("a", "1")]), 4);
        assert_eq!(joined.list.ids("1"), vec!["a", "b", "c"]);
        assert_eq!(joined.left_out, 0);
    }

    #[test]
    fn joining_past_the_cap_keeps_the_saved_products_and_counts_the_rest() {
        let joined = union(
            list(&[("a", "1"), ("b", "1"), ("x", "2")]),
            list(&[("c", "1"), ("d", "1"), ("y", "2")]),
            3,
        );
        assert_eq!(joined.list.ids("1"), vec!["a", "b", "c"]);
        assert_eq!(joined.list.ids("2"), vec!["x", "y"]);
        assert_eq!(joined.left_out, 1);
    }

    #[test]
    fn changes_of_one_browser_keep_what_another_saved() {
        let saved = list(&[("a", "1"), ("phone", "1")]);
        let before = list(&[("a", "1"), ("b", "1")]);
        let after = list(&[("b", "1"), ("desk", "1")]);
        let merged = apply_changes(&saved, &before, &after, 4);
        assert_eq!(merged.ids("1"), vec!["phone", "desk"]);
    }

    #[test]
    fn changes_past_the_cap_are_not_saved() {
        let saved = list(&[("a", "1"), ("b", "1")]);
        let merged = apply_changes(&saved, &ProductList::default(), &list(&[("c", "1")]), 2);
        assert_eq!(merged.ids("1"), vec!["a", "b"]);
    }

    #[test]
    fn joining_twice_changes_nothing() {
        let once = union(list(&[("a", "1")]), list(&[("b", "1")]), 4).list;
        let twice = union(once.clone(), list(&[("b", "1")]), 4).list;
        assert_eq!(once, twice);
    }
}
