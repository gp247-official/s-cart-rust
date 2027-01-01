//! The checkout pages (S05 address, delivery and payment; S06 confirmation) and their forms. Every step is a plain form
//! followed by a redirect, so a whole purchase works without JavaScript and a reload asks nothing again; scripts get the
//! same outcome as `HX-Redirect` or JSON (ADR-storefront-checkout-draft-and-steps). Placing the order is always a plain
//! form: it may end at a payment gateway.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-story US-LW-checkout-payment-note
// @aidlc-story US-LW-checkout-city-district
// @aidlc-story US-LW-checkout-total-freshness
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-story US-LW-commerce-tracking-events
// @aidlc-adr ADR-storefront-checkout-draft-and-steps
// @aidlc-adr ADR-storefront-place-order-web

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::kernel::{Currency, StoreId};
use gp247_front::frontend_template_dev::domain::form_state::FormState;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::storefront::application::context::{flash, keep_form, page_locale};
use laravel::cache;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use super::auth::{captcha_html, passes_captcha, see};
use super::order::{go_to_gateway, order_page_url};
use crate::payment_request::application::gateways::CheckoutMethod;
use crate::shop_address::domain::field::Context;
use crate::shop_admin::application::order::place::{Placed, order_of_token};
use crate::shop_admin::application::order::write::{Channel, WebFacts};
use crate::shop_admin::application::{customer, customer_address};
use crate::shop_shipping::domain::rate::RateSnapshot;
use crate::storefront::application::captcha::CHECKOUT;
use crate::storefront::application::cart;
use crate::storefront::application::checkout::draft::{Draft, kept, order_made_with};
use crate::storefront::application::checkout::place::{NotPlaced, complete, place, save_address};
use crate::storefront::application::checkout::{AddressAnswer, Checkout, NotOffered, Place, checkout_fields};
use crate::storefront::application::customer_auth::account::CustomerAccount;
use crate::storefront::application::order_view::address_line;
use crate::storefront::application::priced_cart::{BlockedLine, LineBlock};
use crate::storefront::domain::cart::Cart;
use crate::storefront::domain::checkout::{Step, path};
use crate::storefront::domain::quote::{Quote, amount_text};
use crate::storefront::infrastructure::forms::{Posted, address_block, profile_fields};
use crate::storefront::infrastructure::middleware::CurrentCustomer;
use crate::storefront::infrastructure::respond::{ScreenSpec, ShopPage, prepare, private_screen};
use crate::storefront::infrastructure::routes::{self, RouteUrls};

/// Seconds one order placement may hold its checkout.
const PLACE_LOCK_SECONDS: i64 = 30;
/// Seconds a second press of the button waits for the first.
const PLACE_WAIT_SECONDS: i64 = 5;
/// Longest browser name an order keeps.
const USER_AGENT_MAX: usize = 255;

/// Query of the checkout page.
#[laravel::query]
pub struct CheckoutQuery {
    /// Step to show.
    step: Option<String>,
    /// Address of the book to fill the form with.
    address: Option<String>,
}

/// A prepared checkout page with its checkout, or where to go instead.
type Opened = Result<(ShopPage, Checkout), Response>;

/// Opens the checkout of this store; an empty cart, or one with goods that cannot be sold, goes back to the cart with
/// the reason.
async fn open(session: &Session, screen: ScreenId, customer: CurrentCustomer) -> laravel::Result<Opened> {
    let shop = prepare(screen, session).await?;
    let at = Place {
        store: shop.page.store.clone(),
        locale: shop.page.locale.clone(),
        currency: shop.currency.clone(),
    };
    let texts = translator().await?;
    let Some(checkout) = Checkout::open(session, at, customer.0, &RouteUrls).await? else {
        flash(session, "warning", texts.get("cart.cart_empty", &[]));
        return Ok(Err(see(&routes::cart_url())));
    };
    if !checkout.blocked.is_empty() {
        return Ok(Err(back_to_cart(session, &checkout.blocked, &texts)));
    }
    Ok(Ok((shop, checkout)))
}

/// Back to the cart, saying which products cannot be ordered and why.
fn back_to_cart(session: &Session, blocked: &[BlockedLine], texts: &Translator) -> Response {
    for line in blocked {
        let name = ("name", line.name.as_str());
        let text = match &line.reason {
            LineBlock::Gone => texts.get("checkout.line_gone", &[name]),
            LineBlock::NotForSale => texts.get("checkout.line_not_for_sale", &[name]),
            LineBlock::Quantity => texts.get("checkout.line_quantity", &[name]),
            LineBlock::BelowMinimum(min) => {
                texts.get("checkout.line_minimum", &[name, ("min", &min.normalized().to_string())])
            }
            LineBlock::OverStock => texts.get("checkout.line_over_stock", &[name]),
        };
        flash(session, "error", text);
    }
    if blocked.is_empty() {
        flash(session, "warning", texts.get("cart.cart_empty", &[]));
    }
    see(&routes::cart_url())
}

/// Figures of the order so far, each with its name. Taxes and the delivery are there once they say something.
///
/// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
pub fn total_rows(quote: &Quote, delivered: bool) -> Vec<(&'static str, &laravel::numeric::Decimal)> {
    let zero = laravel::numeric::Decimal::from(0);
    [
        ("subtotal", &quote.subtotal, true),
        ("tax", &quote.tax, quote.tax > zero),
        ("shipping", &quote.shipping, delivered),
        ("discount", &quote.discount, quote.discount > zero),
        ("other_fee", &quote.other_fee, quote.other_fee > zero),
        ("total", &quote.total, true),
    ]
    .into_iter()
    .filter(|(_, _, shown)| *shown)
    .map(|(code, amount, _)| (code, amount))
    .collect()
}

/// The figures of [`total_rows`] as the page shows them (`dataTotal` of the data map).
fn totals(quote: &Quote, currency: &Currency, delivered: bool, texts: &Translator) -> Value {
    Value::Array(
        total_rows(quote, delivered)
            .into_iter()
            .map(|(code, amount)| {
                json!({
                    "code": code,
                    "title": texts.get(&format!("order.totals.{code}"), &[]),
                    "value": amount_text(currency, amount),
                    "text": currency.format_converted(amount, false),
                })
            })
            .collect(),
    )
}

/// The steps of the order (`steps` of the data map).
fn steps_view(checkout: &Checkout, current: Step, texts: &Translator) -> Value {
    Value::Array(
        path(checkout.needs())
            .into_iter()
            .map(|step| {
                json!({
                    "code": step.code(),
                    "title": texts.get(&format!("checkout.step_{}", step.code()), &[]),
                    "url": step_url(step),
                    "done": checkout.step(step) == step && step < current,
                    "current": step == current,
                })
            })
            .collect(),
    )
}

/// Address of `step`.
fn step_url(step: Step) -> String {
    match step {
        Step::Confirm => routes::confirm_url(),
        step => format!("{}?step={}", routes::checkout_url(), step.code()),
    }
}

/// A delivery as the page offers it.
fn rate_view(rate: &RateSnapshot, chosen: Option<&RateSnapshot>, currency: &Currency, texts: &Translator) -> Value {
    let days = match (rate.eta_min_days, rate.eta_max_days) {
        (Some(min), Some(max)) if min != max => format!("{min}–{max}"),
        (Some(days), _) | (None, Some(days)) => days.to_string(),
        (None, None) => String::new(),
    };
    let eta = if days.is_empty() {
        days
    } else {
        texts.get("checkout.eta_days", &[("days", &days)])
    };
    json!({
        "key": rate.rate_id,
        "title": rate.title,
        "value": amount_text(currency, &rate.display_amount),
        "text": currency.format_converted(&rate.display_amount, false),
        "eta": eta,
        "selected": chosen.is_some_and(|chosen| chosen.rate_id == rate.rate_id),
    })
}

/// A payment method as the page offers it.
fn method_view(method: &CheckoutMethod, chosen: Option<&str>, texts: &Translator) -> Value {
    json!({
        "key": method.key,
        "title": texts.get(&method.label_key, &[]),
        "note": method.note,
        "image": method.image_url,
        "selected": chosen == Some(method.key.as_str()),
    })
}

/// The address of the order as the page shows it (`shippingAddress`).
fn address_view(draft: &Draft) -> Value {
    let get = |key: &str| draft.header.get(key).cloned().flatten().unwrap_or_default();
    let mut view = Map::from_iter([
        (
            "name".to_string(),
            json!(format!("{} {}", get("first_name"), get("last_name")).trim()),
        ),
        (
            "text".to_string(),
            json!(address_line(|part| draft.header.get(part)?.as_deref())),
        ),
    ]);
    for (key, value) in &draft.header {
        if key != "address_meta" {
            view.insert(key.clone(), json!(value.clone().unwrap_or_default()));
        }
    }
    Value::Object(view)
}

/// What the address form starts with: the answers given, else the address asked for, else the customer's default one.
struct Prefill {
    person: BTreeMap<&'static str, String>,
    address: BTreeMap<String, String>,
    meta: Option<String>,
    from: Option<String>,
    book: Vec<Value>,
}

/// Person fields of the form.
const PERSON: [&str; 7] = [
    "first_name",
    "last_name",
    "first_name_kana",
    "last_name_kana",
    "email",
    "phone",
    "company",
];

async fn prefill(checkout: &Checkout, asked: Option<&str>) -> laravel::Result<Prefill> {
    let draft = &checkout.draft;
    let get = |key: &str| draft.header.get(key).cloned().flatten().unwrap_or_default();
    let mut filled = Prefill {
        person: PERSON.into_iter().map(|field| (field, get(field))).collect(),
        address: draft.address_block(),
        meta: draft.header.get("address_meta").cloned().flatten(),
        from: draft.address_from.clone(),
        book: Vec::new(),
    };
    let Some(account) = &checkout.customer else {
        return Ok(filled);
    };
    let Some(record) = customer::find(&account.id, &None).await? else {
        return Ok(filled);
    };
    let rows = customer_address::list(&record).await?;
    let wanted = match asked {
        Some(id) => rows.iter().find(|row| row.id == id),
        None if draft.has_address() => None,
        None => rows.iter().find(|row| row.id == record.address_id).or(rows.first()),
    };
    if let Some(row) = wanted {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let email = filled.person.remove("email").filter(|email| !email.is_empty());
        filled.person = BTreeMap::from([
            ("first_name", row.first_name.clone()),
            ("last_name", text(&row.last_name)),
            ("first_name_kana", text(&row.first_name_kana)),
            ("last_name_kana", text(&row.last_name_kana)),
            ("email", email.unwrap_or_else(|| text(&record.email))),
            ("phone", text(&row.phone)),
            ("company", text(&record.company)),
        ]);
        filled.address = row.address();
        filled.meta = row.address_meta.clone();
        filled.from = Some(row.id.clone());
    }
    filled.book = rows
        .iter()
        .map(|row| {
            let address = row.address();
            json!({
                "id": row.id,
                "name": format!("{} {}", row.first_name, row.last_name.as_deref().unwrap_or_default()).trim(),
                "text": address_line(|part| address.get(part).map(String::as_str)),
                "is_default": row.id == record.address_id,
                "selected": filled.from.as_deref() == Some(row.id.as_str()),
                "use_url": format!("{}?step=address&address={}", routes::checkout_url(), row.id),
            })
        })
        .collect();
    Ok(filled)
}

/// The variables both checkout screens share.
fn shared(checkout: &Checkout, step: Step, texts: &Translator) -> Map<String, Value> {
    let quote = checkout.quote();
    let currency = &checkout.at.currency;
    Map::from_iter([
        ("step".to_string(), json!(step.code())),
        ("steps".to_string(), steps_view(checkout, step, texts)),
        (
            "cartItem".to_string(),
            json!(checkout.goods.views(&quote, currency, true)),
        ),
        (
            "dataTotal".to_string(),
            totals(&quote, currency, checkout.rate().is_some(), texts),
        ),
        ("shippingAddress".to_string(), address_view(&checkout.draft)),
        ("attributesGroup".to_string(), json!({})),
        ("comment".to_string(), json!(checkout.draft.comment)),
        (
            "checkout_urls".to_string(),
            json!({
                "process": routes::checkout_process_url(),
                "place": routes::place_order_url(),
                "cart": routes::cart_url(),
            }),
        ),
    ])
}

/// The `begin_checkout` event, once per checkout.
fn report_begin(session: &Session, shop: &mut ShopPage, checkout: &mut Checkout) {
    if checkout.draft.begun {
        return;
    }
    checkout.draft.begun = true;
    checkout.keep(session);
    let quote = checkout.quote();
    let currency = &checkout.at.currency;
    let items: Vec<Value> = checkout
        .goods
        .views(&quote, currency, true)
        .into_iter()
        .map(|item| json!({ "id": item.id, "sku": item.sku, "name": item.name, "price": item.price, "qty": item.qty }))
        .collect();
    shop.page.common.commerce_events.push(json!({
        "event": "begin_checkout",
        "currency": currency.code.as_str(),
        "value": amount_text(currency, &quote.subtotal),
        "items": items,
    }));
}

/// The checkout page at the step asked for, or at the first one still to answer.
///
/// # Errors
///
/// Database, cache or container failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn show(
    session: Session,
    customer: CurrentCustomer,
    Query(query): Query<CheckoutQuery>,
) -> laravel::Result<Response> {
    let (mut shop, mut checkout) = match open(&session, ScreenId::Checkout, customer).await? {
        Ok(opened) => opened,
        Err(elsewhere) => return Ok(elsewhere),
    };
    let texts = translator().await?;
    let asked = query.step.as_deref().and_then(Step::parse);
    let step = checkout.step(asked.unwrap_or(Step::Confirm));
    if step == Step::Confirm {
        return Ok(see(&routes::confirm_url()));
    }
    report_begin(&session, &mut shop, &mut checkout);
    let mut own = shared(&checkout, step, &texts);
    own.insert("storeCheckout".into(), json!({ "id": shop.page.store.as_str() }));
    own.insert("totalMethod".into(), json!([]));
    for name in ["shippingMethod", "paymentMethod", "countries", "fields"] {
        own.insert(name.into(), json!([]));
    }
    match step {
        Step::Address => {
            let form = shop.page.common.form.clone();
            let filled = prefill(&checkout, query.address.as_deref()).await?;
            let set = checkout_fields(&shop.page.store).await?;
            let block = address_block(
                &shop.page.store,
                &shop.page.locale,
                Context::Checkout,
                &form,
                &filled.address,
                filled.meta.as_deref(),
                "storefront-checkout",
            )
            .await?;
            own.insert(
                "fields".into(),
                Value::Array(profile_fields(&set, &form, &filled.person, &texts)),
            );
            own.insert("countries".into(), block["countries"].clone());
            own.insert("address_block".into(), block);
            own.insert("addressList".into(), Value::Array(filled.book));
            own.insert("address_from".into(), json!(filled.from));
            own.insert("can_save_address".into(), json!(checkout.customer.is_some()));
        }
        Step::Shipping => {
            let rates: Vec<Value> = checkout
                .rates(&session)
                .await?
                .iter()
                .map(|rate| rate_view(rate, checkout.draft.rate.as_ref(), &checkout.at.currency, &texts))
                .collect();
            own.insert("shippingMethod".into(), Value::Array(rates));
        }
        Step::Payment => {
            let chosen = checkout.draft.payment.as_deref();
            let methods: Vec<Value> = checkout
                .methods()
                .await?
                .iter()
                .map(|method| method_view(method, chosen, &texts))
                .collect();
            own.insert("paymentMethod".into(), Value::Array(methods));
        }
        Step::Confirm => {}
    }
    let spec = ScreenSpec {
        screen: ScreenId::Checkout,
        title: texts.get("checkout.page_title", &[]),
        route: "checkout",
        url: routes::checkout_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    private_screen(shop, spec, own).await
}

/// Starts the checkout from the cart (S-Cart PHP `checkout.prepare`). Nothing is prepared: the checkout page reads the
/// cart itself.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn prepare_checkout(session: Session) -> laravel::Result<Response> {
    page_locale(&session).await?;
    Ok(see(&routes::checkout_url()))
}

/// Answers a step: the next page, or the same one with what is wrong, for a plain form, a script or a JSON client.
fn answer(request: &Request, session: &Session, target: &str, refused: Option<&FormState>) -> Response {
    if request.header("hx-request") != Some("true") && request.wants_json() {
        let body = json!({
            "ok": refused.is_none(),
            "redirect": target,
            "errors": refused.map(|form| json!(form.errors)).unwrap_or_else(|| json!({})),
        });
        let status = if refused.is_some() { 422 } else { 200 };
        return Json(body).into_response().with_status(status);
    }
    if let Some(form) = refused {
        keep_form(session, form);
    }
    if request.header("hx-request") == Some("true") {
        return Response::new("").with_header("hx-redirect", target);
    }
    see(target)
}

/// `elsewhere`, a page that replaces the checkout (the cart, whose goods cannot be ordered), for whoever asked: a script
/// or a JSON client is told where to go instead of being given that page.
fn left(request: &Request, elsewhere: Response) -> Response {
    let target = elsewhere
        .headers()
        .get("location")
        .and_then(|to| to.to_str().ok())
        .unwrap_or_default()
        .to_string();
    if request.header("hx-request") == Some("true") {
        return Response::new("").with_header("hx-redirect", &target);
    }
    if request.wants_json() {
        return Json(json!({ "ok": false, "redirect": target, "errors": {} }))
            .into_response()
            .with_status(409);
    }
    elsewhere
}

/// Takes the answer of one step.
///
/// # Errors
///
/// Database, cache or container failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn process(session: Session, customer: CurrentCustomer, request: Request) -> laravel::Result<Response> {
    let posted = Posted::read(&request)?;
    let (_, mut checkout) = match open(&session, ScreenId::Checkout, customer).await? {
        Ok(opened) => opened,
        Err(elsewhere) => return Ok(left(&request, elsewhere)),
    };
    let texts = translator().await?;
    let asked = Step::parse(&posted.text("step")).unwrap_or(Step::Address);
    let step = checkout.step(asked);
    if step != asked || step == Step::Confirm {
        return Ok(answer(&request, &session, &step_url(step), None));
    }
    let not_offered = |refused: NotOffered, field: &str, mut form: FormState| {
        form.refuse(field, texts.get(refused.0, &[]));
        form
    };
    let refused = match step {
        Step::Address => {
            let from = Some(posted.text("address_from")).filter(|id| !id.is_empty());
            let taken = AddressAnswer {
                person: posted.profile(),
                address: posted.address(),
                comment: posted.text("comment"),
                save: checkout.customer.is_some() && posted.ticked("save_address"),
                from,
            };
            match checkout.answer_address(&taken).await? {
                Ok(()) => None,
                Err(problems) => Some(posted.refused(&problems).await?),
            }
        }
        Step::Shipping => match checkout
            .answer_shipping(&session, &posted.text("shippingMethod"))
            .await?
        {
            Ok(()) => None,
            Err(refused) => Some(not_offered(refused, "shippingMethod", posted.typed().await?)),
        },
        _ => match checkout.answer_payment(&posted.text("paymentMethod")).await? {
            Ok(()) => None,
            Err(refused) => Some(not_offered(refused, "paymentMethod", posted.typed().await?)),
        },
    };
    if let Some(form) = refused {
        return Ok(answer(&request, &session, &step_url(step), Some(&form)));
    }
    checkout.keep(&session);
    let next = path(checkout.needs())
        .into_iter()
        .find(|other| *other > step)
        .unwrap_or(Step::Confirm);
    Ok(answer(&request, &session, &step_url(checkout.step(next)), None))
}

/// The confirmation page: everything once more, at what it costs now.
///
/// # Errors
///
/// Database, cache or container failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-total-freshness
pub async fn confirm(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    let (mut shop, mut checkout) = match open(&session, ScreenId::CheckoutConfirm, customer).await? {
        Ok(opened) => opened,
        Err(elsewhere) => return Ok(elsewhere),
    };
    let texts = translator().await?;
    let missing = checkout.step(Step::Confirm);
    if missing != Step::Confirm {
        return Ok(see(&step_url(missing)));
    }
    if let Some(chosen) = checkout.rate().cloned() {
        checkout.draft.rate = checkout.settled_rate(&session, chosen).await?;
        checkout.keep(&session);
        if checkout.draft.rate.is_none() {
            flash(&session, "warning", texts.get("cart.shipping_rate_changed", &[]));
            return Ok(see(&step_url(Step::Shipping)));
        }
    }
    let method = if checkout.needs().payment {
        let key = checkout.draft.payment.clone().unwrap_or_default();
        let Some(method) = checkout.methods().await?.into_iter().find(|method| method.key == key) else {
            checkout.draft.payment = None;
            checkout.keep(&session);
            return Ok(see(&step_url(Step::Payment)));
        };
        Some(method)
    } else {
        None
    };
    report_begin(&session, &mut shop, &mut checkout);
    let mut own = shared(&checkout, Step::Confirm, &texts);
    own.insert(
        "paymentMethodData".into(),
        method.as_ref().map_or(Value::Null, |method| {
            method_view(method, Some(method.key.as_str()), &texts)
        }),
    );
    own.insert(
        "shippingMethodData".into(),
        checkout.rate().map_or(Value::Null, |rate| {
            rate_view(rate, Some(rate), &checkout.at.currency, &texts)
        }),
    );
    own.insert("checkout_token".into(), json!(checkout.draft.token));
    own.insert("quote_mark".into(), json!(checkout.quote_mark()?));
    own.insert("captcha_html".into(), captcha_html(CHECKOUT).await?);
    let spec = ScreenSpec {
        screen: ScreenId::CheckoutConfirm,
        title: texts.get("checkout.step_confirm", &[]),
        route: "checkout.confirm",
        url: routes::confirm_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    private_screen(shop, spec, own).await
}

/// What the request says about the shopper's browser.
///
/// AI-DLC: unit storefront · story US-LW-006
pub fn web_facts(request: &Request) -> WebFacts {
    let agent: String = request
        .header("user-agent")
        .unwrap_or_default()
        .chars()
        .take(USER_AGENT_MAX)
        .collect();
    let device = if agent.contains("iPad") || agent.contains("Tablet") {
        "tablet"
    } else if agent.contains("Mobi") {
        "mobile"
    } else {
        "desktop"
    };
    WebFacts {
        domain: Some(request.host().to_string()).filter(|host| !host.is_empty()),
        ip: Some(request.ip().to_string()),
        device_type: Some(device.to_string()),
        user_agent: Some(agent).filter(|agent| !agent.is_empty()),
        ..WebFacts::default()
    }
}

/// An order made by this request or an earlier one, and how to leave the checkout.
enum Outcome {
    /// The order exists; the payment request to open, if any.
    Placed(Placed, Option<CustomerAccount>),
    /// Go there instead.
    Elsewhere(Response),
}

/// Places the order confirmed on the page.
///
/// # Errors
///
/// Database, cache or container failures (nothing placed).
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub async fn place_order(session: Session, customer: CurrentCustomer, request: Request) -> laravel::Result<Response> {
    let posted = Posted::read(&request)?;
    let store = routes::store();
    // WHY first: every way out of here is an address in the language of the page.
    let locale = page_locale(&session).await?;
    let token = posted.text("checkout_token");
    if let Some(id) = order_made_with(&session, &token) {
        return Ok(see(&order_page_url(&id)));
    }
    let Some(draft) = kept(&session, &store) else {
        return Ok(see(&routes::cart_url()));
    };
    if draft.token != token {
        // WHY the confirmation: another tab started this checkout again; what it shows now is what counts.
        return Ok(see(&routes::confirm_url()));
    }
    let lock = cache::lock(&format!("gp247-checkout:{token}"), PLACE_LOCK_SECONDS.seconds())?;
    // WHY only to wait: the unique token in the database is what makes one order; a lost cache or a slow first request
    // must not keep the second one from its answer.
    let held = lock.block(PLACE_WAIT_SECONDS.seconds()).await.is_ok();
    let outcome = place_once(&session, &store, customer, &request, &posted, &draft).await;
    if held && let Err(error) = lock.release().await {
        laravel::report(error);
    }
    let (placed, account) = match outcome? {
        Outcome::Placed(placed, account) => (placed, account),
        Outcome::Elsewhere(response) => return Ok(response),
    };
    if !placed.replayed
        && let Some(account) = &account
    {
        save_address(&account.id, &draft, &locale).await;
    }
    match placed.request {
        Some(id) => go_to_gateway(&session, id, draft.payment.as_deref().unwrap_or_default(), &placed.id).await,
        None => Ok(see(&order_page_url(&placed.id))),
    }
}

/// The part of [`place_order`] that runs one request at a time per checkout.
async fn place_once(
    session: &Session,
    store: &StoreId,
    customer: CurrentCustomer,
    request: &Request,
    posted: &Posted,
    draft: &Draft,
) -> laravel::Result<Outcome> {
    if let Some(id) = order_of_token(Channel::Web, store, &draft.token).await? {
        complete(session, store, draft, None, &id)?;
        let placed = Placed {
            id,
            replayed: true,
            request: None,
        };
        return Ok(Outcome::Placed(placed, None));
    }
    let (_, mut checkout) = match open(session, ScreenId::CheckoutConfirm, customer).await? {
        Ok(opened) => opened,
        Err(elsewhere) => return Ok(Outcome::Elsewhere(elsewhere)),
    };
    let texts = translator().await?;
    if checkout.draft.token != draft.token {
        flash(session, "warning", texts.get("cart.price_changed_review", &[]));
        return Ok(Outcome::Elsewhere(see(&routes::confirm_url())));
    }
    let mut form = FormState::default();
    if !passes_captcha(CHECKOUT, posted, request, &texts, &mut form).await? {
        keep_form(session, &form);
        return Ok(Outcome::Elsewhere(see(&routes::confirm_url())));
    }
    let ordered = Cart {
        lines: checkout
            .goods
            .lines
            .iter()
            .map(|priced| (priced.key.clone(), priced.line.clone()))
            .collect(),
        ..cart::load(session)
    };
    let placed = place(session, &mut checkout, &posted.text("quote_mark"), web_facts(request)).await?;
    let elsewhere = match placed {
        Ok(placed) => {
            complete(session, store, draft, Some(&ordered), &placed.id)?;
            return Ok(Outcome::Placed(placed, checkout.customer));
        }
        Err(NotPlaced::Blocked(blocked)) => back_to_cart(session, &blocked, &texts),
        Err(NotPlaced::Step(step, message)) => {
            flash(session, "warning", texts.get(message, &[]));
            see(&step_url(step))
        }
        Err(NotPlaced::Changed) => {
            flash(session, "warning", texts.get("checkout.changed_review", &[]));
            see(&routes::confirm_url())
        }
        Err(NotPlaced::CustomerGone) => see(&routes::login_url()),
    };
    Ok(Outcome::Elsewhere(elsewhere))
}
