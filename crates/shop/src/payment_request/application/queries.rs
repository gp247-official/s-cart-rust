//! The list of payment requests on the admin screen (S-Cart PHP `PaymentRequestManager` list): filters by direction,
//! status (expired read from the due time), purpose and store, a search over party and description, and the
//! creators' names read once per page.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-admin-screen
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-adr ADR-payment-request-admin-and-pay-page

use std::collections::BTreeMap;

use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use laravel::db::{self, col};
use laravel::pagination::Paginator;
use laravel::time::Timestamp;

use super::records::{RequestRow, requests};
use crate::payment_request::domain::model::DisplayStatus;

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "id",
        label: "admin.payment_request.id",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "party_name",
        label: "admin.payment_request.party_name",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "party_email",
        label: "admin.payment_request.party_email",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "description",
        label: "admin.payment_request.description",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "amount",
        label: "admin.payment_request.amount",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "expires_at",
        label: "admin.payment_request.expires_at",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "created_at",
        label: "admin.payment_request.created_at",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; newest first.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "id",
    default_dir: SortDir::Desc,
};

/// Filters of the list.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListFilters {
    /// `in` / `out`.
    pub direction: Option<String>,
    /// Display status (`open`, `partially_settled`, `settled`, `cancelled`, `expired`).
    pub status: Option<DisplayStatus>,
    /// Purpose key.
    pub purpose: Option<String>,
}

/// Requests of the list in `query` / `filters` for an administrator of `store` (`None`: every store) at `now`.
fn matching(query: &ListQuery, filters: &ListFilters, store: Option<&str>, now: Timestamp) -> db::Builder {
    let rows = requests(store)
        .filter(col("direction").eq_if_some(filters.direction.clone()))
        .filter(col("purpose").eq_if_some(filters.purpose.clone()));
    let rows = match filters.status {
        Some(DisplayStatus::Expired) => rows.filter(col("status").eq("open") & col("expires_at").lt(now)),
        Some(DisplayStatus::Open) => {
            rows.filter(col("status").eq("open") & db::any([col("expires_at").is_null(), col("expires_at").ge(now)]))
        }
        Some(other) => rows.filter(col("status").eq(other.as_str())),
        None => rows,
    };
    rows.when_some(query.keyword.clone(), |rows, keyword| {
        let mut any: Vec<db::Condition> = LIST.search_columns().map(|c| col(c.key).contains(&keyword)).collect();
        if let Ok(id) = keyword.trim_start_matches('#').parse::<i64>() {
            any.push(col("id").eq(id));
        }
        rows.filter(db::any(any))
    })
}

/// A page of requests.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn list(
    query: &ListQuery,
    filters: &ListFilters,
    store: Option<&str>,
    now: Timestamp,
) -> laravel::Result<Paginator<RequestRow>> {
    let order = match query.dir {
        SortDir::Asc => col(query.sort).asc(),
        SortDir::Desc => col(query.sort).desc(),
    };
    matching(query, filters, store, now)
        .order_by(order)
        .order_by(col("id").desc())
        .paginate::<RequestRow>(query.per_page)
        .page(query.page)
        .await
}

/// Newest requests about `subject_id` of `subject_type`, at most `limit` (the screen of the subject lists them).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-SADM-order-payment-request-balance
pub async fn of_subject(subject_type: &str, subject_id: &str, limit: u64) -> laravel::Result<Vec<RequestRow>> {
    requests(None)
        .filter(col("subject_type").eq(subject_type) & col("subject_id").eq(subject_id))
        .order_by(col("id").desc())
        .limit(limit)
        .get()
        .await
}

/// Names of the administrators `ids`, in one query.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub async fn admin_names(ids: &[String]) -> laravel::Result<BTreeMap<String, String>> {
    #[derive(db::FromRow)]
    struct Row {
        id: String,
        name: Option<String>,
        username: String,
    }
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = db::query!("SELECT id, name, username FROM gp247_admin_user WHERE id IN ({...ids})")
        .select_as::<Row>()
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let name = r.name.filter(|n| !n.trim().is_empty()).unwrap_or(r.username);
            (r.id, name)
        })
        .collect())
}
