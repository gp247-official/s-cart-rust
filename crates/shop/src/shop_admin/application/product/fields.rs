//! The fields of a product an outside system owns — price, cost, on sale or not — changed without the rest of the form.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-product-fields

use laravel::db;
use laravel::numeric::Decimal;

use super::review::{PROMOTION_PRICE_INVALID, promoted_from};
use crate::compat_foundation::domain::stock_policy::ProductKind;
use crate::seo::hooks as seo_hooks;
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::events::{ProductChanged, ProductSaved, catalog_changed};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};

/// A group lists other products and is never sold itself.
const NOT_OF_A_GROUP: CatalogRule = CatalogRule::Explained {
    key: "admin.product.group_has_no_price",
    count: None,
};

/// What to change; `None` leaves a field as it is.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-product-fields
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldChange {
    /// Selling price, base currency.
    pub price: Option<Decimal>,
    /// Cost, base currency.
    pub cost: Option<Decimal>,
    /// On sale.
    pub status: Option<bool>,
}

/// The row being changed.
#[derive(Debug, db::FromRow)]
struct Current {
    price: Option<Decimal>,
    cost: Option<Decimal>,
    status: i16,
    approve: i16,
    alias: String,
    kind: i16,
}

/// Changes product `id` of `context.store`; the last one to write wins. Nothing is written or told when nothing differs. The pages of
/// the shop read products again once it is saved for good.
///
/// # Errors
///
/// Outer: `404` for a product not in the store; database failures. Inner: the refused fields — a price no higher than a promotion the
/// product is sold at, a price or cost of a group, which has none of its own.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-product-fields
pub async fn change_fields(
    context: &WriteContext,
    id: &str,
    change: &FieldChange,
) -> laravel::Result<Result<(), Vec<CatalogProblem>>> {
    let store = context.store.as_str();
    db::transaction(async |_| {
        let current = db::query!(
            "SELECT price, cost, COALESCE(status, 0) AS status, COALESCE(approve, 0) AS approve, COALESCE(alias, '') AS alias,
                    COALESCE(kind, 0) AS kind
             FROM gp247_shop_product WHERE id = {id} AND store_id = {store} FOR UPDATE"
        )
        .select_as::<Current>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
        if ProductKind::from_stored(current.kind) == ProductKind::Group {
            let refused: Vec<CatalogProblem> = [("price", &change.price), ("cost", &change.cost)]
                .into_iter()
                .filter(|(_, amount)| amount.is_some())
                .map(|(name, _)| CatalogProblem::new(name, NOT_OF_A_GROUP))
                .collect();
            if !refused.is_empty() {
                return Ok(Err(refused));
            }
        }
        let price = change.price.as_ref().filter(|price| current.price.as_ref() != Some(*price));
        let cost = change.cost.as_ref().filter(|cost| current.cost.as_ref() != Some(*cost));
        let status = change.status.map(i16::from).filter(|status| *status != current.status);
        let fields: Vec<String> = [("price", price.is_some()), ("cost", cost.is_some()), ("status", status.is_some())]
            .into_iter()
            .filter(|(_, changed)| *changed)
            .map(|(name, _)| name.to_owned())
            .collect();
        if fields.is_empty() {
            return Ok(Ok(()));
        }
        if let Some(price) = price
            && promoted_from(id, price).await?
        {
            return Ok(Err(vec![CatalogProblem::new("price", PROMOTION_PRICE_INVALID)]));
        }
        let now = status.unwrap_or(current.status);
        db::query!(
            "UPDATE gp247_shop_product SET price = COALESCE({price}::numeric, price), cost = COALESCE({cost}::numeric, cost),
                    status = {now}, updated_at = (clock_timestamp() AT TIME ZONE 'UTC')::timestamp(0)
             WHERE id = {id}"
        )
        .update()
        .await?;
        if status.is_some() {
            let shown = now == 1 && current.approve == 1;
            let alias = current.alias.as_str();
            seo_hooks::saved("product", id, store, Some(alias), alias, shown, None).await?;
        }
        ProductSaved {
            id: id.to_owned(),
            created: false,
        }
        .dispatch()
        .await?;
        ProductChanged {
            id: id.to_owned(),
            store_id: store.to_owned(),
            fields,
            status: i64::from(now),
        }
        .dispatch()
        .await?;
        // WHY after: a page that read the product before the write was saved would keep the old one.
        db::after_commit(|| async {
            catalog_changed().await;
            seo_hooks::committed().await;
            Ok(())
        })
        .await?;
        Ok(Ok(()))
    })
    .await
}
