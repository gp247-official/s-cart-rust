//! Storefront forms of the review box: write, change and remove one's own review. Only for signed-in customers,
//! only where the plugin runs, a few per hour per customer, and behind the store's captcha for the `review` page.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-login-required
// @aidlc-story US-product-rating-submit-review
// @aidlc-story US-product-rating-customer-edit-delete
// @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::infrastructure::middleware::{ExtensionRoute, extension_enabled};
use gp247_front::frontend_template_dev::domain::form_state::FormState;
use gp247_front::storefront::application::context::{flash, keep_form};
use gp247_front::storefront::application::visitor::recognize_visitor;
use gp247_shop::storefront::application::captcha::captcha_for;
use gp247_shop::storefront::application::customer_auth::account::CustomerAccount;
use gp247_shop::storefront::infrastructure::forms::Posted;
use gp247_shop::storefront::infrastructure::middleware::{CurrentCustomer, require_customer};
use gp247_shop::storefront::infrastructure::routes::product_route_url;
use laravel::http::middleware::Throttle;
use laravel::http::{IntoResponse, Next, Response, middleware};
use laravel::prelude::*;
use laravel::routing::Router;

use crate::CONFIG_KEY;
use crate::application::queries::product;
use crate::application::service::{ReviewError, ReviewInput, Reviewer, remove_own, submit, update_own};
use crate::domain::review::{CONTENT_MAX, ReviewStatus, TextError};

/// Captcha page key of the review form (S-Cart PHP).
pub const CAPTCHA_PAGE: &str = "review";
/// Reviews, changes and removals one customer may send per hour.
pub const WRITES_PER_HOUR: u32 = 10;
/// Path of the review form.
const SUBMIT_PATH: &str = "/product-rating/review";
/// Form area of the review box (keys of `form.errors`).
const AREA: &str = "product_rating";

/// Mounts the review forms.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
pub fn routes(route: &mut Router) {
    route
        .middleware(extension_enabled(ExtensionRoute::plugin(CONFIG_KEY)))
        .group(|route| {
            route.middleware(recognize_visitor).group(|route| {
                route.middleware(require_customer).group(|route| {
                    route.post(SUBMIT_PATH, store).middleware(limit_customer);
                    route
                        .post("/product-rating/review/{id}/update", update)
                        .middleware(limit_customer);
                    route
                        .post("/product-rating/review/{id}/delete", destroy)
                        .middleware(limit_customer);
                });
            });
        });
}

/// URL of the review form.
pub fn submit_url() -> String {
    laravel::url::route(store, ()).unwrap_or_else(|_| SUBMIT_PATH.to_string())
}

/// URL of the form changing review `id`.
pub fn update_url(id: i32) -> String {
    laravel::url::route(update, id).unwrap_or_else(|_| "#".into())
}

/// URL of the form removing review `id`.
pub fn delete_url(id: i32) -> String {
    laravel::url::route(destroy, id).unwrap_or_else(|_| "#".into())
}

/// Allows one customer [`WRITES_PER_HOUR`] review forms an hour.
///
/// # Errors
///
/// `429` past the limit; cache failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
#[middleware]
pub async fn limit_customer(request: Request, next: Next) -> laravel::Result<Response> {
    let customer = request
        .extension::<CurrentCustomer>()
        .and_then(|current| current.0.as_ref().map(|account| account.id.clone()))
        .unwrap_or_else(|| request.ip_network());
    Throttle::per_hour(WRITES_PER_HOUR)
        .bucket("product-rating")
        .by(customer)
        .handle(request, next)
        .await
}

/// The store of the request.
fn store_of() -> StoreId {
    current_store().unwrap_or_else(StoreId::root)
}

/// The reviewer behind `account`.
fn reviewer(account: &CustomerAccount, request: &Request) -> Reviewer {
    Reviewer {
        id: account.id.clone(),
        name: account.name(),
        ip: request.ip().to_string(),
    }
}

/// Goes back to `target` after a form.
fn see(target: &str) -> Response {
    Redirect::to(target).status(303).into_response()
}

/// The page the customer came from on this site, else the site root.
fn back(request: &Request) -> String {
    local_target(
        request.header("referer").unwrap_or_default(),
        request.header("host").unwrap_or_default(),
    )
}

/// `referer` as a path of this site (`host`); anything pointing elsewhere becomes `/` (no open redirect).
fn local_target(referer: &str, host: &str) -> String {
    let path = if referer.starts_with('/') {
        referer.to_string()
    } else {
        let rest = referer
            .strip_prefix("https://")
            .or_else(|| referer.strip_prefix("http://"))
            .unwrap_or_default();
        match rest.split_once('/') {
            Some((authority, path)) if !host.is_empty() && authority.eq_ignore_ascii_case(host) => format!("/{path}"),
            _ => return "/".to_string(),
        }
    };
    // WHY: `//host` and `/\host` are read by browsers as another site.
    if path.starts_with("//") || path.starts_with("/\\") {
        "/".to_string()
    } else {
        path
    }
}

/// Puts the refusal `error` on `form`.
fn refuse(form: &mut FormState, error: &ReviewError, texts: &Translator) {
    let (field, key, params): (&str, &str, Vec<(&str, String)>) = match error {
        ReviewError::Rating(max) => (
            "rating",
            "product_rating.rating_invalid",
            vec![("max", max.to_string())],
        ),
        ReviewError::Text {
            field,
            problem: TextError::TooLong(max),
        } => (field, "product_rating.text_too_long", vec![("max", max.to_string())]),
        ReviewError::Text { field, .. } => (field, "product_rating.text_required", Vec::new()),
        ReviewError::NotPurchased => ("rating", "product_rating.not_purchased", Vec::new()),
        ReviewError::AlreadyReviewed => ("rating", "product_rating.already_reviewed", Vec::new()),
        ReviewError::LoginRequired => ("rating", "product_rating.login_required", Vec::new()),
        _ => ("rating", "product_rating.not_found", Vec::new()),
    };
    let params: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
    form.refuse(format!("{AREA}.{field}"), texts.get(key, &params));
}

/// What was typed, kept for the form shown again (never the captcha answer), cut to the longest accepted text so a
/// refused oversized post does not grow the session.
fn typed(posted: &Posted) -> FormState {
    FormState::typed([
        (
            format!("{AREA}.rating"),
            posted.text("rating").chars().take(4).collect(),
        ),
        (
            format!("{AREA}.content"),
            posted.text("content").chars().take(CONTENT_MAX).collect(),
        ),
    ])
}

/// The submitted rating and text.
fn input(posted: &Posted) -> ReviewInput {
    ReviewInput {
        rating: posted.text("rating").trim().parse().unwrap_or(0),
        content: posted.text("content"),
    }
}

/// The text telling the customer where their review stands.
fn saved_text(status: ReviewStatus, texts: &Translator) -> String {
    texts.get(
        if status == ReviewStatus::Approved {
            "product_rating.published"
        } else {
            "product_rating.awaiting_moderation"
        },
        &[],
    )
}

/// Writes a review of the posted product.
///
/// # Errors
///
/// `404` for a product the store does not sell; `422` for a body that is not a form; database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-submit-review
pub async fn store(session: Session, current: CurrentCustomer, request: Request) -> laravel::Result<Response> {
    let account = current.account()?;
    let posted = Posted::read(&request)?;
    let texts = translator().await?;
    let store = store_of();
    let product_id = posted.text("product_id");
    let Some(target) = product(&store, product_id.trim()).await? else {
        return Err(laravel::abort(404));
    };
    let target = format!("{}#reviews", product_route_url(&target.alias));
    let mut form = typed(&posted);
    if let Some(captcha) = captcha_for(&store, CAPTCHA_PAGE).await?
        && !captcha
            .accepts(&posted.text(captcha.field()), &request.ip().to_string())
            .await
    {
        form.refuse(format!("{AREA}.captcha"), texts.get("customer.captcha_failed", &[]));
        keep_form(&session, &form);
        return Ok(see(&target));
    }
    match submit(
        &store,
        product_id.trim(),
        &reviewer(&account, &request),
        &input(&posted),
    )
    .await?
    {
        Ok(status) => flash(&session, "success", saved_text(status, &texts)),
        Err(error) => {
            refuse(&mut form, &error, &texts);
            keep_form(&session, &form);
        }
    }
    Ok(see(&target))
}

/// Changes the customer's review `id`.
///
/// # Errors
///
/// `422` for a body that is not a form; database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-customer-edit-delete
pub async fn update(
    Params(id): Params<i32>,
    session: Session,
    current: CurrentCustomer,
    request: Request,
) -> laravel::Result<Response> {
    let account = current.account()?;
    let posted = Posted::read(&request)?;
    let texts = translator().await?;
    match update_own(&store_of(), id, &reviewer(&account, &request), &input(&posted)).await? {
        Ok(status) => flash(&session, "success", saved_text(status, &texts)),
        Err(ReviewError::NotFound) => return Err(laravel::abort(404)),
        Err(error) => {
            let mut form = typed(&posted);
            refuse(&mut form, &error, &texts);
            keep_form(&session, &form);
        }
    }
    Ok(see(&back(&request)))
}

/// Removes the customer's review `id` (its order stays used).
///
/// # Errors
///
/// `404` for a review that is not the customer's; database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-customer-edit-delete
pub async fn destroy(
    Params(id): Params<i32>,
    session: Session,
    current: CurrentCustomer,
    request: Request,
) -> laravel::Result<Response> {
    let account = current.account()?;
    let texts = translator().await?;
    match remove_own(&store_of(), id, &reviewer(&account, &request)).await? {
        Ok(()) => flash(&session, "success", texts.get("product_rating.removed", &[])),
        Err(_) => return Err(laravel::abort(404)),
    }
    Ok(see(&back(&request)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_back_never_leaves_the_site() {
        assert_eq!(local_target("/product/a.html?x=1", "shop.test"), "/product/a.html?x=1");
        assert_eq!(
            local_target("https://shop.test/product/a.html", "shop.test"),
            "/product/a.html"
        );
        assert_eq!(local_target("https://evil.test/phish", "shop.test"), "/");
        assert_eq!(local_target("//evil.test/phish", "shop.test"), "/");
        assert_eq!(local_target("javascript:alert(1)", "shop.test"), "/");
        assert_eq!(local_target("", "shop.test"), "/");
        assert_eq!(local_target("https://shop.test.evil/x", "shop.test"), "/");
        assert_eq!(local_target("https://shop.test//evil.test/x", "shop.test"), "/");
        assert_eq!(local_target("/\\evil.test", "shop.test"), "/");
    }
}
