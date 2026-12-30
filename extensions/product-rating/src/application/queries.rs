//! Reads of the reviews: the product a review is about, the orders that entitle a customer, the approved reviews of
//! a product with their summary, a customer's own reviews and the admin list. Removed reviews (`deleted_at`) only
//! count to keep their order used.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-list-reviews
// @aidlc-story US-product-rating-per-order-entitlement
// @aidlc-story US-product-rating-store-scope
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::StoreId;
use gp247_shop::shop_admin::domain::order::status::{CANCELED, FAILED};
use laravel::db::{self, col};
use laravel::pagination::Paginator;
use serde::Serialize;

use crate::domain::entitlement::{Entitlement, EntitlementFacts, decide};
use crate::domain::review::RatingScale;
use crate::domain::summary::{Summary, summarize};

/// Table of reviews.
pub const TABLE: &str = "gp247_product_review";
/// Approved reviews shown per page of a product.
pub const PER_PAGE: u32 = 5;

/// A product that can be reviewed in a store.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
#[derive(Debug, Clone, PartialEq, Eq, db::FromRow)]
pub struct ReviewedProduct {
    /// Id.
    pub id: String,
    /// The store that sells it.
    pub store_id: String,
    /// Alias of its page.
    pub alias: String,
}

/// The active, approved product `id` of `store`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
pub async fn product(store: &StoreId, id: &str) -> laravel::Result<Option<ReviewedProduct>> {
    let store = store.as_str();
    db::query!(
        "SELECT id, store_id, COALESCE(alias, '') AS alias FROM gp247_shop_product
         WHERE id = {id} AND store_id = {store} AND status = 1 AND approve = 1"
    )
    .select_one_as()
    .await
}

/// Orders of `customer` in `store` that contain `product` and count as a purchase (not cancelled, not failed),
/// oldest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-per-order-entitlement
pub async fn qualifying_orders(store: &StoreId, customer: &str, product: &str) -> laravel::Result<Vec<String>> {
    let store = store.as_str();
    let excluded = [CANCELED, FAILED];
    db::query!(
        "SELECT o.id FROM gp247_shop_order o
         WHERE o.customer_id = {customer} AND o.store_id = {store} AND o.status NOT IN ({...excluded})
           AND EXISTS (SELECT 1 FROM gp247_shop_order_detail d WHERE d.order_id = o.id AND d.product_id = {product})
         ORDER BY o.created_at, o.id"
    )
    .select_as::<(String,)>()
    .await
    .map(|rows| rows.into_iter().map(|(id,)| id).collect())
}

/// Orders already spent by a review of `customer` on `product`, removed reviews included (`""` = no order).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-per-order-entitlement
pub async fn used_orders(customer: &str, product: &str) -> laravel::Result<Vec<String>> {
    db::query!("SELECT order_id FROM gp247_product_review WHERE customer_id = {customer} AND product_id = {product}")
        .select_as::<(String,)>()
        .await
        .map(|rows| rows.into_iter().map(|(id,)| id).collect())
}

/// Whether `customer` (`None`: a visitor) may review `product` in `store`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-per-order-entitlement
pub async fn entitlement(
    store: &StoreId,
    customer: Option<&str>,
    product: &str,
    require_purchased: bool,
) -> laravel::Result<Entitlement> {
    let Some(customer) = customer else {
        return Ok(decide(&EntitlementFacts::default()));
    };
    let qualifying_orders = qualifying_orders(store, customer, product).await?;
    Ok(decide(&EntitlementFacts {
        signed_in: true,
        require_purchased,
        qualifying_orders,
        used_orders: used_orders(customer, product).await?,
    }))
}

/// Counts of the approved reviews of `product` in `store` by rating.
#[derive(Debug, db::FromRow)]
struct RatingCount {
    rating: i16,
    reviews: i64,
}

/// Summary of the approved reviews of `product` in `store`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-list-reviews
pub async fn summary(store: &StoreId, product: &str, scale: RatingScale) -> laravel::Result<Summary> {
    let store = store.as_str();
    let rows: Vec<RatingCount> = db::query!(
        "SELECT rating, COUNT(*) AS reviews FROM gp247_product_review
         WHERE product_id = {product} AND store_id = {store} AND status = 1 AND deleted_at IS NULL
         GROUP BY rating"
    )
    .select_as()
    .await?;
    let counts: Vec<(i16, u32)> = rows
        .into_iter()
        .map(|row| (row.rating, u32::try_from(row.reviews).unwrap_or(u32::MAX)))
        .collect();
    Ok(summarize(&counts, scale))
}

/// A review as the product page shows it.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-list-reviews
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct ShownReview {
    /// Id.
    pub id: i32,
    /// Name the customer had when writing.
    pub customer_name: String,
    /// Stars.
    pub rating: i16,
    /// Text (plain).
    pub content: String,
    /// Date written (`YYYY-MM-DD`).
    pub date: String,
    /// Tied to a purchase.
    pub verified: bool,
    /// The shop's answer.
    pub reply: String,
    /// `0` pending, `1` approved, `2` rejected (own reviews only show other states).
    pub status: i16,
}

/// Page `page` (from 1) of the approved reviews of `product` in `store`, newest first, and the number of pages.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-list-reviews
pub async fn approved_page(
    store: &StoreId,
    product: &str,
    page: u32,
    total: u32,
) -> laravel::Result<(Vec<ShownReview>, u32, u32)> {
    let pages = total.div_ceil(PER_PAGE).max(1);
    let page = page.clamp(1, pages);
    if total == 0 {
        return Ok((Vec::new(), 1, 1));
    }
    // WHY the same rule as the summary: every approved rating from 1 to 10 (S-Cart PHP counts them whatever the
    // store's current scale), so the count and the list never disagree.
    let max = i16::from(RatingScale::TEN.max());
    let offset = i64::from((page - 1) * PER_PAGE);
    let limit = i64::from(PER_PAGE);
    let store = store.as_str();
    let rows = db::query!(
        "SELECT id, COALESCE(customer_name, '') AS customer_name, rating, COALESCE(content, '') AS content,
                COALESCE(to_char(created_at, 'YYYY-MM-DD'), '') AS date, order_id <> '' AS verified,
                COALESCE(reply_content, '') AS reply, status
         FROM gp247_product_review
         WHERE product_id = {product} AND store_id = {store} AND status = 1 AND deleted_at IS NULL
           AND rating BETWEEN 1 AND {max}
         ORDER BY created_at DESC, id DESC LIMIT {limit} OFFSET {offset}"
    )
    .select_as()
    .await?;
    Ok((rows, page, pages))
}

/// The reviews `customer` wrote on `product` in `store` that are not removed, newest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-customer-edit-delete
pub async fn own_reviews(store: &StoreId, customer: &str, product: &str) -> laravel::Result<Vec<ShownReview>> {
    let store = store.as_str();
    db::query!(
        "SELECT id, COALESCE(customer_name, '') AS customer_name, rating, COALESCE(content, '') AS content,
                COALESCE(to_char(created_at, 'YYYY-MM-DD'), '') AS date, order_id <> '' AS verified,
                COALESCE(reply_content, '') AS reply, status
         FROM gp247_product_review
         WHERE product_id = {product} AND store_id = {store} AND customer_id = {customer} AND deleted_at IS NULL
         ORDER BY created_at DESC, id DESC"
    )
    .select_as()
    .await
}

/// Columns of the admin list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "product_name",
        label: "admin.product_rating.product",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "customer_name",
        label: "admin.product_rating.customer",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "rating",
        label: "admin.product_rating.rating",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "content",
        label: "admin.product_rating.content",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "status",
        label: "admin.product_rating.status",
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

/// What the admin list allows; newest first.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "created_at",
    default_dir: SortDir::Desc,
};

/// A review as the moderation screen shows it.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AdminReview {
    /// Id.
    pub id: i32,
    /// Store of the review.
    pub store_id: String,
    /// Product id.
    pub product_id: String,
    /// Product name (first description found), else its SKU.
    pub product_name: String,
    /// Customer name.
    pub customer_name: String,
    /// Stars.
    pub rating: i16,
    /// Text.
    pub content: String,
    /// `0` pending, `1` approved, `2` rejected.
    pub status: i16,
    /// Reason code of a rejection.
    pub reject_reason: String,
    /// Note of a rejection.
    pub reject_note: String,
    /// The shop's answer.
    pub reply: String,
    /// Tied to a purchase.
    pub verified: bool,
    /// Date written.
    pub created_at: String,
}

/// Rows of the admin list: the review with its product's name (first description found, else its SKU).
fn admin_rows() -> db::Builder {
    db::table(TABLE)
        .select([
            col("id").into(),
            col("store_id").into(),
            col("product_id").into(),
            db::raw!(
                "COALESCE((SELECT d.name FROM gp247_shop_product_description d
                       WHERE d.product_id = gp247_product_review.product_id AND d.name <> '' ORDER BY d.lang LIMIT 1),
                      (SELECT p.sku FROM gp247_shop_product p WHERE p.id = gp247_product_review.product_id),
                      gp247_product_review.product_id)"
            )
            .alias("product_name"),
            db::raw!("COALESCE(customer_name, '')").alias("customer_name"),
            col("rating").into(),
            db::raw!("COALESCE(content, '')").alias("content"),
            col("status").into(),
            db::raw!("COALESCE(reject_reason, '')").alias("reject_reason"),
            db::raw!("COALESCE(reject_note, '')").alias("reject_note"),
            db::raw!("COALESCE(reply_content, '')").alias("reply"),
            db::raw!("order_id <> ''").alias("verified"),
            db::raw!("COALESCE(to_char(created_at, 'YYYY-MM-DD HH24:MI'), '')").alias("created_at"),
        ])
        .filter(col("deleted_at").is_null())
}

/// Restricts `rows` to the stores in `stores` (`None`: every store).
fn in_stores(rows: db::Builder, stores: Option<&[String]>) -> db::Builder {
    rows.when_some(stores.map(<[String]>::to_vec), |rows, stores| {
        rows.filter(col("store_id").is_in(stores))
    })
}

/// Reviews of the stores in `stores` (`None`: every store) matching the list state and `status` (`None`: all).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
pub async fn admin_list(
    query: &ListQuery,
    stores: Option<&[String]>,
    status: Option<i16>,
) -> laravel::Result<Paginator<AdminReview>> {
    let rows = in_stores(admin_rows(), stores)
        .filter(col("status").eq_if_some(status))
        .when_some(query.keyword.clone(), |rows, keyword| {
            rows.filter(col("customer_name").contains(&keyword) | col("content").contains(&keyword))
        });
    let order = match query.dir {
        SortDir::Asc => col(query.sort).asc(),
        SortDir::Desc => col(query.sort).desc(),
    };
    rows.order_by(order)
        .order_by(col("id").desc())
        .paginate::<AdminReview>(query.per_page)
        .page(query.page)
        .await
}

/// Review `id` of the stores in `stores` (`None`: every store), when it is not removed.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-store-scope
pub async fn admin_find(id: i32, stores: Option<&[String]>) -> laravel::Result<Option<AdminReview>> {
    in_stores(admin_rows(), stores)
        .filter(col("id").eq(id))
        .first::<AdminReview>()
        .await
}
