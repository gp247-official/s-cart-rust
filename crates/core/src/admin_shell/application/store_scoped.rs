//! Store scope of admin screens (ADR-admin-shell-admin-store-scope, ADR-admin-shell-list-form-protocol §5):
//! the store an admin request works on, which records it may see and touch, and which store a new record
//! goes to. Handlers never read a store id from the request; they take [`AdminStore`] and ask it.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-store-scoped-resource
// @aidlc-story US-admin-shell-store-scope-ui-root-only
// @aidlc-adr ADR-admin-shell-admin-store-scope
// @aidlc-adr ADR-admin-shell-list-form-protocol

use crate::kernel::{DomainError, StoreId};

/// Store an admin request works on; bound once per request by the `admin_store_scope` middleware.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-store-scoped-resource
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminStore {
    store: StoreId,
    scope_active: bool,
}

impl AdminStore {
    /// The root store, on a site without multi-store.
    pub fn root() -> Self {
        Self {
            store: StoreId::root(),
            scope_active: false,
        }
    }

    /// `store` on a site running several stores; the seam the multi-store plugin binds through.
    pub fn of_many(store: StoreId) -> Self {
        Self {
            store,
            scope_active: true,
        }
    }

    /// The store queries are scoped to.
    pub fn store(&self) -> &StoreId {
        &self.store
    }

    /// Whether the administrator works on the root store.
    pub fn is_root(&self) -> bool {
        self.store.is_root()
    }

    /// Whether the site runs several stores (the store picker shows only then).
    pub fn scope_active(&self) -> bool {
        self.scope_active
    }

    /// Whether the store picker shows: several stores and an administrator of the root store.
    ///
    /// AI-DLC: unit admin-shell · story US-admin-shell-store-scope-ui-root-only
    pub fn picker_visible(&self) -> bool {
        self.scope_active && self.is_root()
    }

    /// Store whose records a store-scoped list loads; `None` when every store's records show (the root
    /// administrator, each row labelled with its store).
    pub fn record_filter(&self) -> Option<&StoreId> {
        (self.scope_active && !self.is_root()).then_some(&self.store)
    }

    /// Whether a record of `record_store` may be read, changed or deleted in this scope. A record outside
    /// it is treated as missing (404), whatever id the browser sent.
    pub fn may_touch(&self, record_store: &str) -> bool {
        match self.record_filter() {
            Some(store) => store.as_str() == record_store,
            None => true,
        }
    }

    /// Store a new record goes to: the scope's store, except for the root administrator of a multi-store
    /// site, who must choose one (`chosen`). The caller still checks that the chosen store exists.
    ///
    /// # Errors
    ///
    /// [`DomainError::InvalidValue`] on field `store_id` when the root administrator chose no store, or a
    /// malformed one, or GLOBAL.
    pub fn creation_store(&self, chosen: Option<&str>) -> Result<StoreId, DomainError> {
        if !self.picker_visible() {
            return Ok(self.store.clone());
        }
        let chosen = chosen
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| DomainError::invalid("store_id", "choose the store of the new record"))?;
        let store = StoreId::parse(chosen)?;
        if store.is_global() {
            return Err(DomainError::invalid("store_id", "a record belongs to one store"));
        }
        Ok(store)
    }

    /// Checks that a record of `record_store` only refers to rows of the same store (foreign keys picked in
    /// the form); filtering the dropdowns is not enough.
    ///
    /// # Errors
    ///
    /// [`DomainError::InvalidValue`] on `field` when `related_store` is another store.
    pub fn same_store(record_store: &str, related_store: &str, field: &'static str) -> Result<(), DomainError> {
        if record_store == related_store {
            Ok(())
        } else {
            Err(DomainError::invalid(field, "belongs to another store"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
    const B: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W";

    fn store(id: &str) -> StoreId {
        StoreId::parse(id).unwrap()
    }

    #[test]
    fn a_single_store_site_works_on_root_and_hides_the_picker() {
        let scope = AdminStore::root();
        assert!(scope.is_root() && !scope.scope_active() && !scope.picker_visible());
        assert_eq!(scope.record_filter(), None);
        assert_eq!(scope.creation_store(Some("other")).unwrap(), StoreId::root());
    }

    #[test]
    fn a_store_administrator_only_sees_and_creates_in_its_store() {
        let scope = AdminStore::of_many(store(A));
        assert!(!scope.picker_visible());
        assert_eq!(scope.record_filter(), Some(&store(A)));
        assert!(scope.may_touch(A));
        assert!(!scope.may_touch(B));
        assert_eq!(scope.creation_store(Some(B)).unwrap(), store(A));
    }

    #[test]
    fn the_root_administrator_of_many_stores_must_choose_a_real_store() {
        let scope = AdminStore::of_many(StoreId::root());
        assert!(scope.picker_visible());
        assert!(scope.may_touch(B));
        assert_eq!(
            scope.creation_store(Some(" STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W ")).unwrap(),
            store(B)
        );
        for chosen in [None, Some(""), Some("0")] {
            assert!(scope.creation_store(chosen).is_err(), "{chosen:?}");
        }
    }

    #[test]
    fn related_rows_must_share_the_record_store() {
        assert!(AdminStore::same_store("1", "1", "category_id").is_ok());
        assert!(AdminStore::same_store("1", "2", "category_id").is_err());
    }
}
