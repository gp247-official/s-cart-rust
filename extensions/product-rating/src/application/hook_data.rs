//! Data of the review box on the product page (hook `shop_product_detail_bottom`): the summary, a page of approved
//! reviews, the visitor's own reviews and whether they may write one, with the form's addresses and captcha.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-storefront-hook
// @aidlc-story US-product-rating-list-reviews
// @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use gp247_front::frontend_template_dev::application::hook_data::{HookDataFuture, HookDataInput, HookDataProvider};
use gp247_shop::storefront::application::captcha::captcha_for;
use gp247_shop::storefront::application::customer_auth::session::signed_in;
use gp247_shop::storefront::infrastructure::routes::login_url;
use serde_json::{Value, json};

use super::queries::{approved_page, entitlement, own_reviews, summary};
use super::settings::settings;
use crate::domain::entitlement::Entitlement;
use crate::infrastructure::storefront::{CAPTCHA_PAGE, delete_url, submit_url, update_url};

/// Query parameter of the review page.
pub const PAGE_PARAM: &str = "review_page";
/// Anchor of the review box.
pub const ANCHOR: &str = "reviews";

/// Builds the review box of a product page.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
#[derive(Debug, Clone, Copy, Default)]
pub struct ReviewBox;

impl HookDataProvider for ReviewBox {
    fn provide<'a>(&'a self, input: &'a HookDataInput) -> HookDataFuture<'a> {
        Box::pin(review_box(input))
    }
}

/// `url` with page `page` of the reviews and the box's anchor.
fn page_link(url: &str, page: u32) -> String {
    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separator}{PAGE_PARAM}={page}#{ANCHOR}")
}

/// Why the visitor cannot write, as a text key (empty when they can).
fn refusal(entitlement: &Entitlement) -> &'static str {
    match entitlement {
        Entitlement::Allowed { .. } => "",
        Entitlement::LoginRequired => "product_rating.login_required",
        Entitlement::NotPurchased => "product_rating.not_purchased",
        Entitlement::AlreadyReviewed => "product_rating.already_reviewed",
    }
}

/// The data of the box for `input`.
async fn review_box(input: &HookDataInput) -> laravel::Result<Value> {
    let product = input.value.get("id").and_then(Value::as_str).unwrap_or_default();
    if product.is_empty() {
        return Err(laravel::Error::msg("the product hook value has no id"));
    }
    let url = input.value.get("url").and_then(Value::as_str).unwrap_or_default();
    let settings = settings(&input.store).await?;
    let summary = summary(&input.store, product, settings.scale).await?;
    let requested = input
        .query
        .get(PAGE_PARAM)
        .and_then(|page| page.trim().parse::<u32>().ok())
        .unwrap_or(1);
    let (reviews, page, pages) = approved_page(&input.store, product, requested, summary.count).await?;
    let customer = match &input.session {
        Some(session) => signed_in(session).await?,
        None => None,
    };
    let customer_id = customer.as_ref().map(|c| c.id.as_str());
    let allowed = entitlement(&input.store, customer_id, product, settings.require_purchased).await?;
    let mine = match customer_id {
        Some(id) => own_reviews(&input.store, id, product).await?,
        None => Vec::new(),
    };
    let mine: Vec<Value> = mine
        .into_iter()
        .map(|review| {
            json!({
                "review": review,
                "update_url": update_url(review.id),
                "delete_url": delete_url(review.id),
            })
        })
        .collect();
    let can_write = matches!(allowed, Entitlement::Allowed { .. });
    let captcha = if can_write {
        captcha_for(&input.store, CAPTCHA_PAGE).await?
    } else {
        None
    };
    Ok(json!({
        "anchor": ANCHOR,
        "summary": summary,
        "reviews": reviews,
        "page": page,
        "pages": pages,
        "prev_url": (page > 1).then(|| page_link(url, page - 1)),
        "next_url": (page < pages).then(|| page_link(url, page + 1)),
        "mine": mine,
        "can_write": can_write,
        "refusal": refusal(&allowed),
        "login_url": login_url(),
        "submit_url": submit_url(),
        "product_id": product,
        "stars": (1..=settings.scale.max()).rev().collect::<Vec<u8>>(),
        "captcha_html": captcha.as_ref().map(|c| c.html().to_string()),
        "captcha_field": captcha.as_ref().map(|c| c.field().to_string()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_links_keep_the_query_and_point_at_the_box() {
        assert_eq!(
            page_link("/product/shirt.html", 2),
            "/product/shirt.html?review_page=2#reviews"
        );
        assert_eq!(page_link("/p.html?lang=vi", 3), "/p.html?lang=vi&review_page=3#reviews");
    }

    #[test]
    fn each_refusal_has_its_text() {
        assert_eq!(
            refusal(&Entitlement::Allowed {
                order_id: String::new()
            }),
            ""
        );
        assert_eq!(refusal(&Entitlement::LoginRequired), "product_rating.login_required");
        assert_eq!(refusal(&Entitlement::NotPurchased), "product_rating.not_purchased");
        assert_eq!(
            refusal(&Entitlement::AlreadyReviewed),
            "product_rating.already_reviewed"
        );
    }
}
