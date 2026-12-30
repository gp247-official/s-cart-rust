//! The cart page (S04) and its actions. Each action answers in three ways from one service: a plain form gets a
//! `303` back with a message (works without JavaScript), a request with `HX-Request` gets the cart page with an
//! `HX-Trigger` event, a request asking for JSON gets the outcome and the cart summary
//! (ADR-storefront-interaction-endpoints).
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-story US-LW-commerce-tracking-events
// @aidlc-adr ADR-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-session-cart

use std::collections::BTreeMap;

use gp247_front::frontend_template_dev::application::render::render_screen;
use gp247_front::frontend_template_dev::domain::common_context::CommonContext;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::seo::application::head::SeoPage;
use gp247_front::storefront::application::context::flash;
use gp247_front::storefront::domain::safe_redirect::back_path;
use laravel::http::{IntoResponse, Response};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::storefront::application::cart::{self, CartError, CartView, EVENTS_SESSION_KEY};
use crate::storefront::domain::quote::amount_text;
use crate::storefront::infrastructure::respond::{ShopPage, prepare, seo_head};
use crate::storefront::infrastructure::routes::{RouteUrls, cart_route_url, cart_url};

/// Adding to the cart.
///
/// AI-DLC: unit storefront · story US-LW-004
#[laravel::input]
#[validate(anyone)]
pub struct AddToCart {
    /// Product id.
    #[validate(required, max_length(36))]
    product_id: String,
    /// Quantity (1 when empty).
    #[validate(max_length(20))]
    qty: Option<String>,
    /// Chosen options: attribute group id → option id.
    attr: Option<BTreeMap<String, String>>,
    /// Page to go back to.
    #[validate(max_length(2048))]
    r#return: Option<String>,
}

/// Changing the quantity of a line.
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
#[laravel::input]
#[validate(anyone)]
pub struct UpdateLine {
    /// Line key.
    #[validate(required, max_length(512))]
    key: String,
    /// New quantity (0 removes the line).
    #[validate(required, max_length(20))]
    qty: String,
    /// Page to go back to.
    #[validate(max_length(2048))]
    r#return: Option<String>,
}

/// Removing a line.
///
/// AI-DLC: unit storefront · story US-LW-004
#[laravel::input]
#[validate(anyone)]
pub struct RemoveLine {
    /// Line key.
    #[validate(required, max_length(512))]
    key: String,
    /// Page to go back to.
    #[validate(max_length(2048))]
    r#return: Option<String>,
}

/// Emptying the cart.
///
/// AI-DLC: unit storefront · story US-LW-004
#[laravel::input]
#[validate(anyone)]
pub struct ClearCart {
    /// Page to go back to.
    #[validate(max_length(2048))]
    r#return: Option<String>,
}

/// Context of the cart page (data map S04).
#[derive(Debug, Serialize)]
struct CartContext {
    #[serde(flatten)]
    common: CommonContext,
    title: String,
    items_by_store: Vec<Value>,
    cart: CartView,
    #[serde(rename = "attributesGroup")]
    attributes_group: Map<String, Value>,
    layout_page: &'static str,
    breadcrumbs: Vec<Value>,
    cart_urls: Value,
    shop_script_url: String,
    block_data: Map<String, Value>,
    seo: Value,
}

/// Shows the cart.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn show(session: Session) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::Cart, &session).await?;
    let view = current_view(&shop, &session).await?;
    render_cart(shop, view).await
}

/// The cart of the session as the page shows it (lines no longer for sale removed and reported).
async fn current_view(shop: &ShopPage, session: &Session) -> laravel::Result<CartView> {
    cart::view(
        session,
        &shop.page.store,
        &shop.page.locale,
        &shop.currency,
        &shop.settings,
        &RouteUrls,
        true,
    )
    .await
}

async fn render_cart(shop: ShopPage, view: CartView) -> laravel::Result<Response> {
    let title = shop.t("cart.page_title").await;
    let breadcrumbs = shop.breadcrumbs(&[(title.as_str(), "")]).await;
    let seo = seo_head(
        &shop,
        SeoPage {
            suffixed: true,
            ..SeoPage::new("cart", cart_route_url(), title.clone())
        },
        &breadcrumbs,
    )
    .await;
    let mut common = shop.page.common;
    if view.dropped > 0 {
        common.flash_messages.push(
            gp247_front::frontend_template_dev::domain::common_context::FlashMessage {
                kind: "warning".into(),
                text: shop_text(&shop.page.locale, "cart.item_removed_unavailable").await,
            },
        );
    }
    // WHY a list: each store is ordered from on its own; a page shows the lines of its own store.
    let items_by_store = if view.items.is_empty() {
        Vec::new()
    } else {
        vec![json!({
            "store": { "id": shop.page.store.as_str(), "name": common.store.name },
            "items": view.items,
            "subtotal": view.subtotal,
        })]
    };
    let context = CartContext {
        title,
        items_by_store,
        cart: view,
        attributes_group: Map::new(),
        layout_page: ScreenId::Cart.layout_page().unwrap_or("shop_cart"),
        breadcrumbs,
        cart_urls: cart_urls(),
        shop_script_url: crate::storefront::infrastructure::routes::script_url(),
        block_data: shop.page.block_data,
        seo: serde_json::to_value(&seo)?,
        common,
    };
    render_screen(ScreenId::Cart, context, shop.page.render).await
}

/// Form actions of the cart page.
pub fn cart_urls() -> Value {
    json!({
        "add": laravel::url::route(add, ()).unwrap_or_default(),
        "update": laravel::url::route(update, ()).unwrap_or_default(),
        "remove": laravel::url::route(remove, ()).unwrap_or_default(),
        "clear": laravel::url::route(clear, ()).unwrap_or_default(),
    })
}

/// Text of `key` in `locale`.
async fn shop_text(locale: &gp247_core::kernel::Locale, key: &str) -> String {
    match laravel::resolve::<gp247_core::compat_foundation::infrastructure::translations::CoreTranslations>().await {
        Ok(store) => store.snapshot().translate(locale, key, None, &[]),
        Err(_) => key.to_string(),
    }
}

/// How the client wants the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    /// A plain form: `303` back with a message.
    Redirect,
    /// `HX-Request`: a page and an `HX-Trigger` event.
    Partial,
    /// JSON.
    Json,
}

/// How `request` wants the answer.
pub(super) fn answer_of(request: &Request) -> Answer {
    if request.header("hx-request") == Some("true") {
        Answer::Partial
    } else if request.wants_json() {
        Answer::Json
    } else {
        Answer::Redirect
    }
}

/// `value` as JSON with every non-ASCII character escaped, so a header carries it intact (browsers read header bytes
/// as Latin-1).
pub(super) fn ascii_json(value: &Value) -> String {
    let mut out = String::new();
    for c in value.to_string().chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

/// Answers a cart action on the page prepared before the change: `error` is `None` on success.
async fn respond(
    request: &Request,
    session: Session,
    mut shop: ShopPage,
    returned: Option<&str>,
    done_key: &'static str,
    error: Option<CartError>,
    event: Option<Value>,
) -> laravel::Result<Response> {
    let message_key = error.as_ref().map_or(done_key, CartError::message_key);
    // WHY: the texts are shared by every list of S-Cart ("Add to :instance success"); here the list is the cart.
    let message = shop
        .t(message_key)
        .await
        .replace(":instance", &shop.t("front.cart").await);
    let answer = answer_of(request);
    if answer == Answer::Redirect {
        flash(&session, if error.is_some() { "error" } else { "success" }, message);
        if let Some(event) = event {
            // WHY: events this request's page took from the session go back with the new one, for the next page.
            let mut events = std::mem::take(&mut shop.page.common.commerce_events);
            events.push(event);
            session.put(EVENTS_SESSION_KEY, events);
        }
        let target = back_path(returned, request.header("referer"), &request.origin(), &cart_url());
        return Ok(Redirect::to(&target).status(303).into_response());
    }
    // WHY one view: the summary and the partial page come from the same read of the changed cart.
    let view = current_view(&shop, &session).await?;
    let summary = json!({ "count": view.count, "total": view.total });
    shop.page.common.cart_summary = Some(summary.clone());
    match answer {
        Answer::Json => {
            let status = if error.is_some() { 422 } else { 200 };
            let body = json!({
                "ok": error.is_none(),
                "message": message,
                "cart_summary": summary,
                "events": event.iter().collect::<Vec<_>>(),
            });
            Ok(Json(body).into_response().with_status(status))
        }
        Answer::Partial => {
            let trigger = json!({
                "gp247:cart-updated": { "ok": error.is_none(), "message": message, "count": summary["count"], "total": summary["total"] },
                "gp247:commerce": event.iter().collect::<Vec<_>>(),
            });
            let page = render_cart(shop, view).await?;
            Ok(page.with_header("hx-trigger", ascii_json(&trigger)))
        }
        Answer::Redirect => unreachable!("answered above"),
    }
}

/// The `add_to_cart` event of line `key` (allowlisted fields in the display currency, no personal data).
async fn added_event(shop: &ShopPage, session: &Session, key: &str, qty: &Decimal) -> laravel::Result<Option<Value>> {
    let view = cart::view(
        session,
        &shop.page.store,
        &shop.page.locale,
        &shop.currency,
        &shop.settings,
        &RouteUrls,
        false,
    )
    .await?;
    let Some(item) = view.items.into_iter().find(|item| item.key == key) else {
        return Ok(None);
    };
    let unit: Decimal = item.price.parse().unwrap_or_else(|_| Decimal::from(0));
    // WHY no conversion: the unit price is already the rounded one of the page, in its currency.
    let value = amount_text(&shop.currency, &(unit * qty));
    Ok(Some(json!({
        "event": "add_to_cart",
        "currency": shop.currency.code.as_str(),
        "value": value,
        "items": [{ "id": item.id, "sku": item.sku, "name": item.name, "price": item.price, "qty": qty.normalized().to_string() }],
    })))
}

/// Parses a quantity field (`1` when empty).
fn quantity(text: Option<&str>) -> Result<Decimal, CartError> {
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        None => Ok(Decimal::from(1)),
        Some(text) => text
            .parse::<Decimal>()
            .map_err(|_| CartError::Rule(crate::storefront::domain::cart::CartRule::InvalidQuantity)),
    }
}

/// Adds a product to the cart.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn add(session: Session, request: Request) -> laravel::Result<Response> {
    let input: AddToCart = request.validate().await?;
    let shop = prepare(ScreenId::Cart, &session).await?;
    let outcome = match quantity(input.qty.as_deref()) {
        Err(error) => Err(error),
        Ok(qty) => cart::add(
            &session,
            &shop.page.store,
            &shop.page.locale,
            &shop.settings,
            &input.product_id,
            &qty,
            &input.attr.clone().unwrap_or_default(),
        )
        .await?
        .map(|key| (key, qty)),
    };
    let event = match &outcome {
        Ok((key, qty)) => added_event(&shop, &session, key, qty).await?,
        Err(_) => None,
    };
    let outcome = outcome.map(|_| ());
    respond(
        &request,
        session,
        shop,
        input.r#return.as_deref(),
        "cart.add_to_cart_success",
        outcome.err(),
        event,
    )
    .await
}

/// Changes the quantity of a line (0 removes it).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
pub async fn update(session: Session, request: Request) -> laravel::Result<Response> {
    let input: UpdateLine = request.validate().await?;
    let shop = prepare(ScreenId::Cart, &session).await?;
    let outcome = match quantity(Some(&input.qty)) {
        Err(error) => Err(error),
        Ok(qty) => cart::update(&session, &shop.page.store, &shop.settings, &input.key, &qty).await?,
    };
    respond(
        &request,
        session,
        shop,
        input.r#return.as_deref(),
        "action.update_success",
        outcome.err(),
        None,
    )
    .await
}

/// Removes a line.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn remove(session: Session, request: Request) -> laravel::Result<Response> {
    let input: RemoveLine = request.validate().await?;
    cart::remove(&session, &input.key);
    let shop = prepare(ScreenId::Cart, &session).await?;
    respond(
        &request,
        session,
        shop,
        input.r#return.as_deref(),
        "cart.remove_from_cart_success",
        None,
        None,
    )
    .await
}

/// Empties the cart.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn clear(session: Session, request: Request) -> laravel::Result<Response> {
    let input: ClearCart = request.validate().await?;
    let shop = prepare(ScreenId::Cart, &session).await?;
    cart::clear(&session, &shop.page.store);
    respond(
        &request,
        session,
        shop,
        input.r#return.as_deref(),
        "cart.clear_success",
        None,
        None,
    )
    .await
}
