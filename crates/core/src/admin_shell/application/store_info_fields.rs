//! Choices of the "Website information" screen that belong to another crate: the currency comes from the shop, the
//! template from the front. Each crate registers its field from its provider's `config` hook; a site without the crate
//! has no such field (ADR-admin-shell-website-info-screen, decision 7).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-009
// @aidlc-adr ADR-admin-shell-website-info-screen

use std::pin::Pin;
use std::sync::Arc;

use laravel::config::Config;
use serde::Serialize;

use crate::kernel::StoreId;

/// Store column another crate decides about.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StoreField {
    /// Default currency of the store.
    Currency,
    /// Storefront template of the store.
    Template,
}

impl StoreField {
    /// Form field and column.
    pub fn key(self) -> &'static str {
        match self {
            Self::Currency => "currency",
            Self::Template => "template",
        }
    }
}

/// A choice offered to the administrator.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoreChoice {
    /// Stored value.
    pub value: String,
    /// Shown text.
    pub label: String,
}

/// Future of a [`StoreInfoField`] method.
pub type StoreFieldFuture<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;

/// A store column whose values another crate knows.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub trait StoreInfoField: Send + Sync + 'static {
    /// The column.
    fn field(&self) -> StoreField;

    /// Values `store` may choose.
    fn choices<'a>(&'a self, store: &'a StoreId) -> StoreFieldFuture<'a, Vec<StoreChoice>>;

    /// Whether `store` may hold `value` from now on. Runs inside the transaction that writes the store: lock here what
    /// must not change until the store is written.
    fn accepts<'a>(&'a self, store: &'a StoreId, value: &'a str) -> StoreFieldFuture<'a, bool>;
}

/// The fields crates registered.
#[derive(Clone, Default)]
pub struct StoreInfoFields(Vec<Arc<dyn StoreInfoField>>);

impl StoreInfoFields {
    /// The registered field of `column`.
    pub fn of(&self, column: StoreField) -> Option<&dyn StoreInfoField> {
        self.0
            .iter()
            .find(|field| field.field() == column)
            .map(|field| &**field)
    }
}

/// Registers `field` from a provider's `config` hook; the first field of a column wins and a second is reported.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub fn register_store_info_field(config: &mut Config, field: Arc<dyn StoreInfoField>) {
    let mut fields = config.get::<StoreInfoFields>().cloned().unwrap_or_default();
    if fields.of(field.field()).is_some() {
        tracing::error!(
            field = field.field().key(),
            "a store field is already registered; the second one is ignored"
        );
        return;
    }
    fields.0.push(field);
    config.set(fields);
}
