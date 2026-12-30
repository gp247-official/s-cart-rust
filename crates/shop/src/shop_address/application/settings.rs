//! Readiness of the address mapping of a store and country (S-Cart PHP `AddressSettings::readiness`).
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-readiness-check

use std::collections::BTreeMap;

use gp247_core::kernel::store_id::StoreId;
use gp247_front::frontend_template_dev::ThemeEngine;

use super::context::AddressContext;
use super::service::provider_for;
use crate::shop_address::domain::mapping::{MappingProblem, problems};
use crate::shop_address::domain::readiness::{ADDRESS_VIEWS, Check, ReadinessInput, checks, uses_shared_block};
use crate::shop_address::domain::switches::{seeded_default, show_key, truthy};

/// Every readiness check of `country` for the context's store.
///
/// A template whose pages cannot be read is not reported (logged): the other checks still help the owner.
///
/// AI-DLC: unit shop-address · story US-shop-address-readiness-check
pub async fn readiness(context: &AddressContext, country: &str) -> Vec<Check> {
    let served = provider_for(context, country).await;
    let shown = |field: &str| {
        let key = show_key(field);
        truthy(&context.config(&key).unwrap_or_else(|| seeded_default(&key).to_string()))
    };
    let orphaned_child = served.as_ref().is_some_and(|p| {
        let rows: BTreeMap<String, String> = p
            .mapping
            .fields
            .iter()
            .map(|(f, r)| (f.clone(), r.component.clone()))
            .collect();
        problems(&p.schema, &rows)
            .values()
            .any(|problem| *problem == MappingProblem::ParentNotMapped)
    });
    let stale_views = stale_views(context.store()).await.unwrap_or_else(|error| {
        tracing::warn!(%error, "the address pages of the store's template could not be checked");
        Vec::new()
    });
    checks(&ReadinessInput {
        mapping: served.as_ref().map(|p| &p.mapping),
        orphaned_child,
        field_shown: &shown,
        served_count: context.served().len(),
        stale_views: &stale_views,
    })
}

/// Address pages the template of `store` has its own copy of, without the shared address block.
///
/// # Errors
///
/// Database or container failures.
async fn stale_views(store: &StoreId) -> laravel::Result<Vec<String>> {
    // WHY: GLOBAL has no store row, so no template; the storefront its administrator looks at is the root store's.
    let store = if store.is_global() {
        StoreId::root()
    } else {
        store.clone()
    };
    let engine = laravel::resolve::<ThemeEngine>().await?;
    let Some(package) = engine.package_of(&store).await? else {
        return Ok(Vec::new());
    };
    let stale = laravel::task::spawn_blocking(move || {
        ADDRESS_VIEWS
            .into_iter()
            .filter(|view| {
                package
                    .view_source(view)
                    .is_some_and(|source| !uses_shared_block(&source))
            })
            .map(str::to_string)
            .collect()
    })
    .await?;
    Ok(stale)
}
