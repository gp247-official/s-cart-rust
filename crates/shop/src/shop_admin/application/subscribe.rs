//! Newsletter subscribers (US-SADM-004, S-Cart PHP `SubscribeManager`): an e-mail address and a switch, owned by
//! one store. An address subscribes once per store (C8: the storefront already treated `(email, store)` as one
//! subscription; the admin screen could create duplicates). E-mail addresses are personal data: never logged.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-customer-write-service

use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::context::{WriteContext, WriteOutcome};
use super::records::{StoreFilter, ordered, scoped, visible_ids};
use crate::shop_admin::domain::customer_fields::EMAIL_MAX;
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule, flag, optional_email};

/// Table of subscribers (created by the front crate).
pub const TABLE: &str = "gp247_front_subscribe";

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "email",
        label: "admin.subscribe.email",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "status",
        label: "admin.subscribe.status",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "created_at",
        label: "admin.created_at",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; newest subscribers first.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "created_at",
    default_dir: SortDir::Desc,
};

/// A subscriber as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct SubscriberRow {
    /// Id.
    pub id: String,
    /// E-mail address.
    pub email: String,
    /// `1` subscribed.
    pub status: i16,
    /// Owning store.
    pub store_id: String,
}

/// Columns read for a row.
const SELECT: [&str; 4] = ["id", "email", "status", "store_id"];

/// A subscriber as the form submits it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubscriberInput {
    /// E-mail address.
    pub email: String,
    /// Switch.
    pub status: String,
}

/// Subscribers matching the list state within `filter`.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(db::table(TABLE).select(SELECT), "store_id", filter).filter(keyword_filter(&LIST, query))
}

/// A page of subscribers.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<SubscriberRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<SubscriberRow>(query.per_page)
        .page(query.page)
        .await
}

/// Subscriber `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<SubscriberRow>> {
    scoped(db::table(TABLE).select(SELECT), "store_id", filter)
        .filter(col("id").eq(id.to_string()))
        .first::<SubscriberRow>()
        .await
}

/// Adds (`id` = `None`) or changes a subscriber of `context.store`.
///
/// # Errors
///
/// Outer: database failures. Inner: a missing or malformed address, an address already subscribed in the store;
/// a subscriber of another store is refused on `store_id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn save(
    context: &WriteContext,
    id: Option<&str>,
    input: &SubscriberInput,
) -> laravel::Result<WriteOutcome<String>> {
    if let Some(id) = id
        && find(id, &Some(context.store.clone())).await?.is_none()
    {
        return Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)]));
    }
    let email = match optional_email(&input.email, EMAIL_MAX) {
        Ok(email) if email.is_empty() => return Ok(Err(vec![CatalogProblem::new("email", CatalogRule::Required)])),
        Ok(email) => email,
        Err(rule) => return Ok(Err(vec![CatalogProblem::new("email", rule)])),
    };
    db::transaction(async |_| {
        // WHY: the table has no unique index (schema shared with S-Cart PHP); the lock on the folded address makes
        // two requests for the same reader take turns, so the check below cannot be passed twice.
        let folded = format!("{}|{}", email.to_lowercase(), context.store.as_str());
        db::query!("SELECT pg_advisory_xact_lock(hashtextextended({folded}::text, 0))")
            .select()
            .await?;
        let store = context.store.as_str();
        let except = id.unwrap_or_default();
        let taken = db::query!(
            "SELECT EXISTS (SELECT 1 FROM gp247_front_subscribe
                            WHERE lower(email) = lower({email}::text) AND store_id = {store}::text AND id <> {except}::text)"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if taken {
            return Ok(Err(vec![CatalogProblem::new("email", CatalogRule::Taken)]));
        }
        let status = flag(&input.status);
        let now = laravel::now();
        let id = match id {
            Some(id) => {
                db::table(TABLE)
                    .filter(col("id").eq(id.to_string()) & col("store_id").eq(store.to_string()))
                    .update(values! { email: email.as_str(), status: status, updated_at: now })
                    .await?;
                id.to_string()
            }
            None => {
                let id = laravel::str::uuid7().to_string();
                db::table(TABLE)
                    .insert(values! {
                        id: id.as_str(), email: email.as_str(), status: status, store_id: store,
                        created_at: now.clone(), updated_at: now,
                    })
                    .await?;
                id
            }
        };
        Ok(Ok(id))
    })
    .await
}

/// Deletes the subscribers among `ids` the administrator may touch.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn delete(ids: &[String], filter: &StoreFilter) -> laravel::Result<u64> {
    let ids = visible_ids(TABLE, ids, filter).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    db::table(TABLE).filter(col("id").is_in(&ids)).delete().await
}
