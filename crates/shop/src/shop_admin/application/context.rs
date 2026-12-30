//! Who writes the catalog and for which store (ADR-shop-admin-catalog-service-layer decision 2): the write
//! services never read the session or the request, so the admin screens, an import and the API write alike.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-adr ADR-shop-admin-catalog-service-layer

use gp247_core::kernel::StoreId;

use crate::shop_admin::domain::problems::CatalogProblem;

/// Author of a catalog write.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    /// An administrator on the admin screens.
    Admin(String),
    /// A data import (plugin, command).
    Import,
    /// The admin API.
    Api,
    /// The customer themselves on the storefront (`None` while registering).
    Shopper(Option<String>),
}

/// Context of one catalog write: the store the record belongs to and its author.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteContext {
    /// Store owning the record (the creation store for a new record).
    pub store: StoreId,
    /// Author.
    pub actor: Actor,
    /// The author works on the root store (may edit site-wide records such as tags).
    pub root: bool,
}

impl WriteContext {
    /// Context of an administrator working on `store`.
    pub fn admin(store: StoreId, admin_id: impl Into<String>, root: bool) -> Self {
        Self {
            store,
            actor: Actor::Admin(admin_id.into()),
            root,
        }
    }

    /// Context of a customer of `store` writing their own data (`None` while registering).
    pub fn shopper(store: StoreId, customer_id: Option<String>) -> Self {
        Self {
            store,
            actor: Actor::Shopper(customer_id),
            root: false,
        }
    }

    /// Context of a data import into `store` (allowed to write site-wide records).
    pub fn import(store: StoreId) -> Self {
        Self {
            root: true,
            store,
            actor: Actor::Import,
        }
    }
}

/// Outcome of a write: the record id, or every refused field (nothing was written).
pub type WriteOutcome<T> = Result<T, Vec<CatalogProblem>>;

/// Refused custom field values as problems of the form, each worded with the name of its field.
///
/// # Errors
///
/// The translations cannot be loaded.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
pub async fn custom_field_problems(
    found: Vec<gp247_core::admin_shell::application::custom_fields::ValueProblem>,
) -> laravel::Result<Vec<crate::shop_admin::domain::problems::CatalogProblem>> {
    use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};
    let labels = gp247_core::admin_shell::application::translator::translator().await?;
    Ok(found
        .into_iter()
        .map(|problem| {
            let message = problem.message(&labels);
            CatalogProblem::new(problem.field, CatalogRule::Worded { message })
        })
        .collect())
}
