//! The wish list (S08) and comparison list (S09) pages and their actions. Adding and removing are two explicit
//! actions, so a form sent twice changes nothing more. Each answers in three ways like the cart: a plain form gets a
//! `303` back with a message, a request with `HX-Request` gets an `HX-Trigger` event (and the list page when it came
//! from it), a request asking for JSON gets the outcome (ADR-storefront-product-list-screens).
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-product-list-screens
// @aidlc-adr ADR-storefront-product-lists

use gp247_front::frontend_template_dev::application::render::render_screen;
use gp247_front::frontend_template_dev::domain::common_context::CommonContext;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::seo::application::head::SeoPage;
use gp247_front::storefront::application::context::flash;
use gp247_front::storefront::domain::safe_redirect::back_path;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::cart::{Answer, answer_of, ascii_json};
use crate::storefront::application::catalog_read::cards;
use crate::storefront::application::product_lists::{self, ListError, current_ids, marks};
use crate::storefront::domain::product_list::ListKind;
use crate::storefront::infrastructure::respond::{ShopPage, prepare, seo_head};
use crate::storefront::infrastructure::routes::{list_route_url, list_url, script_url};

/// Adding or removing one product.
///
/// AI-DLC: unit storefront · story US-LW-004
#[laravel::input]
#[validate(anyone)]
pub struct ListProduct {
    /// Product id (letters, digits, dashes and underscores: it is echoed back in the `HX-Trigger` header).
    #[validate(required, regex(r"\A[A-Za-z0-9_-]{1,36}\z"))]
    product_id: String,
    /// Page to go back to.
    #[validate(max_length(2048))]
    r#return: Option<String>,
    /// List page the form is on (`wishlist` / `compare`): an `HX-Request` then gets that page back.
    #[validate(max_length(20))]
    region: Option<String>,
}

/// Emptying a list.
///
/// AI-DLC: unit storefront · story US-LW-004
#[laravel::input]
#[validate(anyone)]
pub struct ClearList {
    /// Page to go back to.
    #[validate(max_length(2048))]
    r#return: Option<String>,
    /// List page the form is on.
    #[validate(max_length(20))]
    region: Option<String>,
}

/// Context of a list page (data map S08 / S09).
#[derive(Debug, Serialize)]
struct ListContext {
    #[serde(flatten)]
    common: CommonContext,
    title: String,
    #[serde(flatten)]
    list: Map<String, Value>,
    layout_page: &'static str,
    breadcrumbs: Vec<Value>,
    shop_script_url: String,
    block_data: Map<String, Value>,
    seo: Value,
}

/// Screen of list `kind`.
fn screen(kind: ListKind) -> ScreenId {
    match kind {
        ListKind::Wishlist => ScreenId::Wishlist,
        ListKind::Compare => ScreenId::Compare,
    }
}

/// Title key of list `kind`'s page.
fn title_key(kind: ListKind) -> &'static str {
    match kind {
        ListKind::Wishlist => "front.wishlist_page",
        ListKind::Compare => "front.compare_page",
    }
}

/// Renders the page of list `kind` from the session as it is now.
async fn render_list(kind: ListKind, mut shop: ShopPage, session: &Session) -> laravel::Result<Response> {
    let ids = current_ids(session, kind, &shop.page.store).await?;
    shop.marks = marks(session, &shop.page.store);
    let items = cards(&shop.cards(), &ids).await?;
    let title = shop.t(title_key(kind)).await;
    let breadcrumbs = shop.breadcrumbs(&[(title.as_str(), "")]).await;
    let seo = seo_head(
        &shop,
        SeoPage {
            suffixed: true,
            ..SeoPage::new(
                match kind {
                    ListKind::Wishlist => "cart.wishlist",
                    ListKind::Compare => "cart.compare",
                },
                list_route_url(kind),
                title.clone(),
            )
        },
        &breadcrumbs,
    )
    .await;
    // WHY the cards' count: a product without a text in this language is kept but not shown.
    let mut list = json!({ "count": items.len(), "items": items });
    if kind == ListKind::Compare {
        list["max"] = json!(kind.cap());
    }
    let mut common = shop.page.common;
    common.wishlist_summary = Some(json!({ "count": shop.marks.count(ListKind::Wishlist) }));
    common.compare_summary = Some(json!({ "count": shop.marks.count(ListKind::Compare) }));
    let context = ListContext {
        title,
        list: Map::from_iter([(kind.key().to_string(), list)]),
        layout_page: screen(kind).layout_page().unwrap_or_default(),
        breadcrumbs,
        shop_script_url: script_url(),
        block_data: shop.page.block_data,
        seo: serde_json::to_value(&seo)?,
        common,
    };
    render_screen(screen(kind), context, shop.page.render).await
}

/// Shows list `kind`.
async fn show(kind: ListKind, session: Session) -> laravel::Result<Response> {
    let shop = prepare(screen(kind), &session).await?;
    render_list(kind, shop, &session).await
}

/// What a list action asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Add,
    Remove,
    Clear,
}

/// Answers a list action: `error` is `None` on success.
#[allow(clippy::too_many_arguments)] // WHY: one answer for three actions; a struct would only rename the arguments.
async fn respond(
    request: &Request,
    session: Session,
    shop: ShopPage,
    kind: ListKind,
    product: Option<&str>,
    returned: Option<&str>,
    region: Option<&str>,
    message: String,
    error: Option<ListError>,
) -> laravel::Result<Response> {
    let answer = answer_of(request);
    let now = marks(&session, &shop.page.store);
    let in_list = product.is_some_and(|id| match kind {
        ListKind::Wishlist => now.wishlist.contains(id),
        ListKind::Compare => now.compare.contains(id),
    });
    let count = now.count(kind);
    let outcome = json!({
        "ok": error.is_none(),
        "message": message,
        "list": kind.key(),
        "product_id": product,
        "in_list": in_list,
        "count": count,
    });
    match answer {
        Answer::Redirect => {
            flash(&session, if error.is_some() { "error" } else { "success" }, message);
            let target = back_path(returned, request.header("referer"), &request.origin(), &list_url(kind));
            Ok(Redirect::to(&target).status(303).into_response())
        }
        Answer::Json => {
            let status = match error {
                None => 200,
                Some(ListError::Disabled) => 404,
                Some(_) => 422,
            };
            Ok(Json(outcome).into_response().with_status(status))
        }
        Answer::Partial => {
            let trigger = ascii_json(&json!({ "gp247:list-updated": outcome }));
            // WHY: only the list page has a region to replace; elsewhere the event updates the buttons and counts, and
            // building a page of up to 200 cards to throw it away would cost every click.
            let page = if region.and_then(ListKind::from_key) == Some(kind) {
                render_list(kind, shop, &session).await?
            } else {
                ().into_response()
            };
            Ok(page.with_header("hx-trigger", trigger))
        }
    }
}

/// Runs `action` on list `kind` and answers.
async fn change(kind: ListKind, action: Action, session: Session, request: Request) -> laravel::Result<Response> {
    let (product, returned, region) = if action == Action::Clear {
        let input: ClearList = request.validate().await?;
        (None, input.r#return, input.region)
    } else {
        let input: ListProduct = request.validate().await?;
        (Some(input.product_id), input.r#return, input.region)
    };
    let shop = prepare(screen(kind), &session).await?;
    let store = shop.page.store.clone();
    let outcome = match (action, product.as_deref()) {
        (Action::Add, Some(id)) => product_lists::add(&session, kind, &store, &shop.page.locale, &shop.settings, id)
            .await?
            .map(|_| ()),
        (Action::Remove, Some(id)) => {
            product_lists::remove(&session, kind, &store, id);
            Ok(())
        }
        _ => {
            product_lists::clear(&session, kind, &store);
            Ok(())
        }
    };
    let error = outcome.err();
    let message = match (error, action) {
        (Some(error), _) => shop.t(error.message_key(kind)).await,
        (None, Action::Add) => shop.t("cart.add_to_cart_success").await,
        (None, Action::Remove) => shop.t("cart.remove_from_cart_success").await,
        (None, Action::Clear) => shop.t("cart.list_clear_success").await,
    }
    .replace(":instance", &shop.t(&format!("front.{}", kind.key())).await);
    respond(
        &request,
        session,
        shop,
        kind,
        product.as_deref(),
        returned.as_deref(),
        region.as_deref(),
        message,
        error,
    )
    .await
}

/// Shows the wish list (S08).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn wishlist(session: Session) -> laravel::Result<Response> {
    show(ListKind::Wishlist, session).await
}

/// Shows the comparison list (S09).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn compare(session: Session) -> laravel::Result<Response> {
    show(ListKind::Compare, session).await
}

/// Adds a product to the wish list.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn wishlist_add(session: Session, request: Request) -> laravel::Result<Response> {
    change(ListKind::Wishlist, Action::Add, session, request).await
}

/// Removes a product from the wish list.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn wishlist_remove(session: Session, request: Request) -> laravel::Result<Response> {
    change(ListKind::Wishlist, Action::Remove, session, request).await
}

/// Empties the wish list of this store.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn wishlist_clear(session: Session, request: Request) -> laravel::Result<Response> {
    change(ListKind::Wishlist, Action::Clear, session, request).await
}

/// Adds a product to the comparison list.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn compare_add(session: Session, request: Request) -> laravel::Result<Response> {
    change(ListKind::Compare, Action::Add, session, request).await
}

/// Removes a product from the comparison list.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn compare_remove(session: Session, request: Request) -> laravel::Result<Response> {
    change(ListKind::Compare, Action::Remove, session, request).await
}

/// Empties the comparison list of this store.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn compare_clear(session: Session, request: Request) -> laravel::Result<Response> {
    change(ListKind::Compare, Action::Clear, session, request).await
}
