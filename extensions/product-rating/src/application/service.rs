//! The one write service of reviews: what customers write, edit and remove, and what the shop approves, rejects,
//! answers and deletes. Each change is one transaction with its moderation log line (S-Cart PHP `ReviewService`).
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-submit-review
// @aidlc-story US-product-rating-customer-edit-delete
// @aidlc-story US-product-rating-moderate-review
// @aidlc-story US-product-rating-moderation-accountability
// @aidlc-story US-product-rating-shop-reply
// @aidlc-story US-product-rating-delete-admin-only
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use gp247_core::kernel::StoreId;
use laravel::db::{self, col, values};
use thiserror::Error;

use super::queries::{TABLE, entitlement, product};
use super::settings::settings;
use crate::domain::entitlement::Entitlement;
use crate::domain::review::{
    CONTENT_MAX, LogAction, NOTE_MAX, REPLY_MAX, RejectReason, ReviewStatus, TextError, clean_text,
};

/// Table of the moderation log.
pub const LOG_TABLE: &str = "gp247_product_review_log";
/// Table of review photos.
pub const IMAGE_TABLE: &str = "gp247_product_review_image";

/// Why a review change was refused; each maps to a form field or a message.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ReviewError {
    /// The product does not exist in this store, or is not on sale.
    #[error("the product cannot be reviewed")]
    UnknownProduct,
    /// Nobody is signed in.
    #[error("sign in to review")]
    LoginRequired,
    /// The customer did not buy the product.
    #[error("only customers who bought the product can review it")]
    NotPurchased,
    /// Every purchase already has its review.
    #[error("already reviewed")]
    AlreadyReviewed,
    /// The rating is outside the store's scale.
    #[error("the rating must be between 1 and {0}")]
    Rating(u8),
    /// A text is too long or missing.
    #[error("{field}: {problem}")]
    Text {
        /// Field name.
        field: &'static str,
        /// What is wrong.
        problem: TextError,
    },
    /// A rejection without one of the listed reasons.
    #[error("a reason from the list is required")]
    ReasonRequired,
    /// The review does not exist for this person or store.
    #[error("review not found")]
    NotFound,
}

/// Outcome of a write: the refusal is part of the answer, database failures are the outer error.
pub type WriteOutcome<T> = Result<T, ReviewError>;

/// A customer writing or changing their review.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reviewer {
    /// Customer id.
    pub id: String,
    /// Name shown with the review.
    pub name: String,
    /// Address the review came from.
    pub ip: String,
}

/// What a customer submits.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewInput {
    /// Stars.
    pub rating: i64,
    /// Text (may be empty).
    pub content: String,
}

/// Checks `input` against the store's scale; returns the cleaned text.
fn checked(input: &ReviewInput, max: u8) -> WriteOutcome<String> {
    if !(1..=i64::from(max)).contains(&input.rating) {
        return Err(ReviewError::Rating(max));
    }
    clean_text(&input.content, CONTENT_MAX, false).map_err(|problem| ReviewError::Text {
        field: "content",
        problem,
    })
}

/// Records review `id` with `customer` (`None`: no customer, the shop) as `action`.
async fn log(
    id: i32,
    action: LogAction,
    admin: Option<&str>,
    customer: Option<&str>,
    reason: Option<&str>,
    note: Option<&str>,
) -> laravel::Result<()> {
    db::table(LOG_TABLE)
        .insert(values! {
            review_id: id, action: action.code(), reason_code: reason, note: note,
            admin_id: admin, customer_id: customer, store_id: None::<String>, created_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Writes `reviewer`'s review of `product_id` in `store`; pending unless the store approves automatically.
///
/// # Errors
///
/// Outer: database or configuration failures. Inner: the refusal.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
pub async fn submit(
    store: &StoreId,
    product_id: &str,
    reviewer: &Reviewer,
    input: &ReviewInput,
) -> laravel::Result<WriteOutcome<ReviewStatus>> {
    let settings = settings(store).await?;
    let Some(product) = product(store, product_id).await? else {
        return Ok(Err(ReviewError::UnknownProduct));
    };
    let content = match checked(input, settings.scale.max()) {
        Ok(content) => content,
        Err(error) => return Ok(Err(error)),
    };
    let order_id = match entitlement(store, Some(&reviewer.id), &product.id, settings.require_purchased).await? {
        Entitlement::Allowed { order_id } => order_id,
        Entitlement::LoginRequired => return Ok(Err(ReviewError::LoginRequired)),
        Entitlement::NotPurchased => return Ok(Err(ReviewError::NotPurchased)),
        Entitlement::AlreadyReviewed => return Ok(Err(ReviewError::AlreadyReviewed)),
    };
    let status = ReviewStatus::on_write(settings.auto_approve);
    let (store_id, seller, customer, name, ip) = (
        store.as_str(),
        product.store_id.as_str(),
        reviewer.id.as_str(),
        truncate(&reviewer.name, 100),
        truncate(&reviewer.ip, 45),
    );
    let rating = i16::try_from(input.rating).unwrap_or_default();
    let code = status.code();
    let approved = (status == ReviewStatus::Approved).then(laravel::now);
    let now = laravel::now();
    // WHY ON CONFLICT: a double submit or a race on the same order must not reach a 500; the unique index decides.
    let id = db::query!(
        "INSERT INTO gp247_product_review (store_id, seller_store_id, product_id, customer_id, order_id, customer_name,
             rating, content, status, approved_at, ip, created_at, updated_at)
         VALUES ({store_id}, {seller}, {product_id}, {customer}, {order_id}, {name}, {rating}, {content}, {code},
             {approved}, {ip}, {now}, {now})
         ON CONFLICT (customer_id, order_id, product_id) DO NOTHING
         RETURNING id"
    )
    .insert_returning_id()
    .await?;
    Ok(match id {
        Some(_) => Ok(status),
        None => Err(ReviewError::AlreadyReviewed),
    })
}

/// `text` cut to `max` characters.
fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Changes `reviewer`'s review `id` in `store`; it waits for moderation again unless the store approves
/// automatically, and a previous rejection is cleared.
///
/// # Errors
///
/// Outer: database failures. Inner: [`ReviewError::NotFound`] for a review that is not the customer's, a bad
/// rating or text.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-customer-edit-delete
pub async fn update_own(
    store: &StoreId,
    id: i32,
    reviewer: &Reviewer,
    input: &ReviewInput,
) -> laravel::Result<WriteOutcome<ReviewStatus>> {
    let settings = settings(store).await?;
    let content = match checked(input, settings.scale.max()) {
        Ok(content) => content,
        Err(error) => return Ok(Err(error)),
    };
    let rating = i16::try_from(input.rating).unwrap_or_default();
    let (store_id, customer) = (store.as_str().to_string(), reviewer.id.clone());
    db::transaction(async |_| {
        // WHY only one already shown: a review the shop refused, or has yet to look at, never publishes itself by being
        // saved again — not at the first save, nor at the second.
        let shown = own(id, &store_id, &customer)
            .filter(col("status").eq(ReviewStatus::Approved.code()))
            .lock_for_update()
            .value::<i32>("id")
            .await?
            .is_some();
        let status = ReviewStatus::on_write(settings.auto_approve && shown);
        let changed = own(id, &store_id, &customer)
            .update(values! {
                rating: rating, content: content.as_str(), status: status.code(),
                approved_at: (status == ReviewStatus::Approved).then(laravel::now),
                reject_reason: None::<String>, reject_note: None::<String>, updated_at: laravel::now(),
            })
            .await?;
        if changed == 0 {
            return Ok(Err(ReviewError::NotFound));
        }
        log(id, LogAction::CustomerEdit, None, Some(&customer), None, None).await?;
        Ok(Ok(status))
    })
    .await
}

/// Review `id` of `customer` in `store` that is not removed.
fn own(id: i32, store: &str, customer: &str) -> db::Builder {
    db::table(TABLE)
        .filter(col("id").eq(id))
        .filter(col("store_id").eq(store.to_string()))
        .filter(col("customer_id").eq(customer.to_string()))
        .filter(col("deleted_at").is_null())
}

/// Removes `reviewer`'s review `id`: it disappears but keeps its order used, so a score cannot be written again.
///
/// # Errors
///
/// Outer: database failures. Inner: [`ReviewError::NotFound`].
///
/// AI-DLC: unit plugin-manager · story US-product-rating-customer-edit-delete
pub async fn remove_own(store: &StoreId, id: i32, reviewer: &Reviewer) -> laravel::Result<WriteOutcome<()>> {
    let (store_id, customer) = (store.as_str().to_string(), reviewer.id.clone());
    db::transaction(async |_| {
        let changed = own(id, &store_id, &customer)
            // WHY the text goes (S-Cart PHP `retractByCustomer`): the customer took it back; the row only keeps the
            // order used.
            .update(values! {
                content: None::<String>, reply_content: None::<String>, reply_at: None::<String>,
                reply_by: None::<String>, deleted_at: laravel::now(), updated_at: laravel::now(),
            })
            .await?;
        if changed == 0 {
            return Ok(Err(ReviewError::NotFound));
        }
        log(id, LogAction::CustomerDelete, None, Some(&customer), None, None).await?;
        Ok(Ok(()))
    })
    .await
}

/// Review `id` within `stores` (`None`: every store) that is not removed.
fn moderated(id: i32, stores: Option<&[String]>) -> db::Builder {
    db::table(TABLE)
        .filter(col("id").eq(id))
        .filter(col("deleted_at").is_null())
        .when_some(stores.map(<[String]>::to_vec), |rows, stores| {
            rows.filter(col("store_id").is_in(stores))
        })
}

/// Approves review `id`: it shows on the product.
///
/// # Errors
///
/// Outer: database failures. Inner: [`ReviewError::NotFound`] outside `stores`.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
pub async fn approve(id: i32, admin: &str, stores: Option<&[String]>) -> laravel::Result<WriteOutcome<()>> {
    let (admin, stores) = (admin.to_string(), stores.map(<[String]>::to_vec));
    db::transaction(async |_| {
        let changed = moderated(id, stores.as_deref())
            .update(values! {
                status: ReviewStatus::Approved.code(), approved_at: laravel::now(),
                reject_reason: None::<String>, reject_note: None::<String>, updated_at: laravel::now(),
            })
            .await?;
        if changed == 0 {
            return Ok(Err(ReviewError::NotFound));
        }
        log(id, LogAction::Approve, Some(&admin), None, None, None).await?;
        Ok(Ok(()))
    })
    .await
}

/// Rejects review `id` for `reason` (one of the closed list) with an optional note; the reason is logged.
///
/// # Errors
///
/// Outer: database failures. Inner: [`ReviewError::ReasonRequired`], a note too long, [`ReviewError::NotFound`].
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderation-accountability
pub async fn reject(
    id: i32,
    admin: &str,
    reason: &str,
    note: &str,
    stores: Option<&[String]>,
) -> laravel::Result<WriteOutcome<()>> {
    let Some(reason) = RejectReason::parse(reason) else {
        return Ok(Err(ReviewError::ReasonRequired));
    };
    let note = match clean_text(note, NOTE_MAX, false) {
        Ok(note) => note,
        Err(problem) => return Ok(Err(ReviewError::Text { field: "note", problem })),
    };
    let (admin, stores) = (admin.to_string(), stores.map(<[String]>::to_vec));
    db::transaction(async |_| {
        let stored_note = (!note.is_empty()).then(|| note.clone());
        let changed = moderated(id, stores.as_deref())
            .update(values! {
                status: ReviewStatus::Rejected.code(), approved_at: None::<String>,
                reject_reason: reason.code(), reject_note: stored_note.clone(), updated_at: laravel::now(),
            })
            .await?;
        if changed == 0 {
            return Ok(Err(ReviewError::NotFound));
        }
        log(
            id,
            LogAction::Reject,
            Some(&admin),
            None,
            Some(reason.code()),
            stored_note.as_deref(),
        )
        .await?;
        Ok(Ok(()))
    })
    .await
}

/// Answers review `id` publicly in the shop's name (one answer; a new one replaces it, an empty one withdraws it); the
/// answer is logged as the note, as in S-Cart PHP.
///
/// # Errors
///
/// Outer: database failures. Inner: an empty or too long text, [`ReviewError::NotFound`].
///
/// AI-DLC: unit plugin-manager · story US-product-rating-shop-reply
pub async fn reply(id: i32, admin: &str, text: &str, stores: Option<&[String]>) -> laravel::Result<WriteOutcome<()>> {
    let text = match clean_text(text, REPLY_MAX, false) {
        Ok(text) => text,
        Err(problem) => {
            return Ok(Err(ReviewError::Text {
                field: "reply",
                problem,
            }));
        }
    };
    let (admin, stores) = (admin.to_string(), stores.map(<[String]>::to_vec));
    db::transaction(async |_| {
        // WHY an empty answer withdraws it with its attribution (S-Cart PHP `publishReply`).
        let has = !text.is_empty();
        let changed = moderated(id, stores.as_deref())
            .update(values! {
                reply_content: has.then(|| text.clone()), reply_at: has.then(laravel::now),
                reply_by: has.then(|| admin.clone()), reply_store_id: None::<String>, updated_at: laravel::now(),
            })
            .await?;
        if changed == 0 {
            return Ok(Err(ReviewError::NotFound));
        }
        let note: String = text.chars().take(NOTE_MAX).collect();
        log(id, LogAction::Reply, Some(&admin), None, None, Some(&note)).await?;
        Ok(Ok(()))
    })
    .await
}

/// Deletes the reviews among `ids` within `stores` for good, with their photos and log (an administrator's act,
/// checked by the route); returns how many.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-delete-admin-only
pub async fn delete(ids: &[i32], admin: &str, stores: Option<&[String]>) -> laravel::Result<u64> {
    let (ids, stores) = (ids.to_vec(), stores.map(<[String]>::to_vec));
    db::transaction(async |_| {
        let found: Vec<i32> = db::table(TABLE)
            .select(["id"])
            .filter(col("id").is_in(ids.clone()))
            .when_some(stores.clone(), |rows, stores| {
                rows.filter(col("store_id").is_in(stores))
            })
            .pluck::<i32>("id")
            .await?;
        if found.is_empty() {
            return Ok(0);
        }
        db::table(IMAGE_TABLE)
            .filter(col("review_id").is_in(found.clone()))
            .delete()
            .await?;
        db::table(LOG_TABLE)
            .filter(col("review_id").is_in(found.clone()))
            .delete()
            .await?;
        // WHY: the rows and their log go for good (as S-Cart PHP); the operator's log keeps who deleted what.
        tracing::info!(admin, reviews = ?found, "product reviews deleted by an administrator");
        db::table(TABLE).filter(col("id").is_in(found)).delete().await
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_checked_against_the_scale_and_the_text_limit() {
        let input = |rating, content: &str| ReviewInput {
            rating,
            content: content.to_string(),
        };
        assert_eq!(checked(&input(5, " ok "), 5), Ok("ok".to_string()));
        assert_eq!(checked(&input(6, "ok"), 5), Err(ReviewError::Rating(5)));
        assert_eq!(checked(&input(0, "ok"), 10), Err(ReviewError::Rating(10)));
        assert_eq!(
            checked(&input(3, &"x".repeat(CONTENT_MAX + 1)), 5),
            Err(ReviewError::Text {
                field: "content",
                problem: TextError::TooLong(CONTENT_MAX)
            })
        );
        assert_eq!(truncate("Nguyễn Văn A", 6), "Nguyễn");
    }
}
