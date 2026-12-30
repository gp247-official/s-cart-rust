//! Signing in, registering, resetting a password and confirming an address on the storefront (screens U01–U04, A07).
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-story US-LW-checkout-city-district
// @aidlc-adr ADR-storefront-customer-session-guard
// @aidlc-adr ADR-storefront-customer-credentials

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_front::frontend_template_dev::domain::form_state::FormState;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::storefront::application::context::{flash, keep_form, page_locale};
use gp247_front::storefront::application::visitor::forget_visitor;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::shop_address::domain::field::Context;
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::customer::{CustomerSave, field_set_for, save};
use crate::storefront::application::captcha::{FORGOT, REGISTER, captcha_for};
use crate::storefront::application::customer_auth::account::{CustomerAccount, find_account};
use crate::storefront::application::customer_auth::password_reset::{self, ResetRefusal};
use crate::storefront::application::customer_auth::remember::{REMEMBER_COOKIE, forget_devices, remember};
use crate::storefront::application::customer_auth::session::{INTENDED_SESSION_KEY, close};
use crate::storefront::application::customer_auth::sign_in::{SignInRefusal, attempt, sign_in};
use crate::storefront::application::customer_auth::verification::{
    Verification, VerificationLink, confirm, may_send, must_confirm,
};
use crate::storefront::application::mail::mail_is_on;
use crate::storefront::infrastructure::customer_jobs::{SendResetLink, SendVerificationLink, greet};
use crate::storefront::infrastructure::forms::{Posted, address_block, custom_field_views, profile_fields};
use crate::storefront::infrastructure::middleware::CurrentCustomer;
use crate::storefront::infrastructure::respond::{ScreenSpec, prepare, private_screen};
use crate::storefront::infrastructure::routes;

/// Goes to `target` after a form.
pub(super) fn see(target: &str) -> Response {
    Redirect::to(target).status(303).into_response()
}

/// Whether the captcha guarding form `page`, if any, accepts the posted answer; `form` is told when it does not.
pub(super) async fn passes_captcha(
    page: &str,
    posted: &Posted,
    request: &Request,
    texts: &Translator,
    form: &mut FormState,
) -> laravel::Result<bool> {
    let Some(captcha) = captcha_for(&routes::store(), page).await? else {
        return Ok(true);
    };
    let answer = posted.text(captcha.field());
    if captcha.accepts(&answer, &request.ip().to_string()).await {
        return Ok(true);
    }
    form.refuse("captcha", texts.get("customer.captcha_failed", &[]));
    Ok(false)
}

/// Markup of the captcha guarding form `page`, for the data map (`null` when the form is not guarded).
pub(super) async fn captcha_html(page: &str) -> laravel::Result<Value> {
    Ok(captcha_for(&routes::store(), page)
        .await?
        .map_or(Value::Null, |captcha| json!(captcha.html())))
}

/// Shows `form` again on the page at `target`.
pub(super) fn again(session: &Session, form: &FormState, target: &str) -> Response {
    keep_form(session, form);
    see(target)
}

/// The sign-in page.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub async fn show_login(session: Session) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::Login, &session).await?;
    let spec = ScreenSpec {
        screen: ScreenId::Login,
        title: shop.t("customer.login_title").await,
        route: "customer.login",
        url: routes::login_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    let own = Map::from_iter([("auth_urls".into(), routes::auth_urls())]);
    private_screen(shop, spec, own).await
}

/// Signs a customer in; a wrong password, an unknown address and a locked account get the same message.
///
/// # Errors
///
/// Database, cache or session failures.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub async fn login(session: Session, request: Request) -> laravel::Result<Response> {
    let posted = Posted::read(&request)?;
    page_locale(&session).await?;
    let texts = translator().await?;
    let mut form = posted.typed().await?;
    for field in ["email", "password"] {
        if posted.text(field).trim().is_empty() {
            form.refuse(field, texts.get("admin.catalog.rule.required", &[]));
        }
    }
    if !form.is_accepted() {
        return Ok(again(&session, &form, &routes::login_url()));
    }
    let ip = request.ip().to_string();
    let user_agent = request.header("user-agent").unwrap_or_default().to_string();
    let account = match attempt(&posted.text("email"), &posted.password("password"), &ip, &user_agent).await? {
        Ok(account) => account,
        Err(refusal) => {
            form.refuse(
                "email",
                match refusal {
                    SignInRefusal::Failed => texts.get("customer.sign_in_failed", &[]),
                    SignInRefusal::Throttled(seconds) => {
                        texts.get("customer.sign_in_throttled", &[("seconds", &seconds.to_string())])
                    }
                },
            );
            return Ok(again(&session, &form, &routes::login_url()));
        }
    };
    enter(&session, &account, posted.ticked("remember"), &texts, None).await
}

/// Signs `account` in and goes where the customer was heading, or to `otherwise`, or to the account.
async fn enter(
    session: &Session,
    account: &CustomerAccount,
    remembered: bool,
    texts: &Translator,
    otherwise: Option<String>,
) -> laravel::Result<Response> {
    let intended = session
        .pull::<String>(INTENDED_SESSION_KEY)
        .filter(|path| path.starts_with('/') && !path.starts_with("//") && !path.contains('\\'));
    let left_out = sign_in(session, account).await?;
    if left_out.cart > 0 {
        flash(session, "warning", texts.get("cart.item_removed_unavailable", &[]));
    }
    for kind in left_out.lists.keys() {
        let list = texts.get(&format!("front.{}", kind.key()), &[]);
        flash(
            session,
            "warning",
            texts.get("cart.list_items_left_out", &[]).replace(":list", &list),
        );
    }
    let target = intended.or(otherwise).unwrap_or_else(routes::account_url);
    let response = see(&target);
    Ok(if remembered {
        response.with_cookie(remember(account).await?)
    } else {
        response
    })
}

/// Signs the customer out on this browser and forgets every remembered one. An administrator signed in on the same
/// browser stays signed in.
///
/// # Errors
///
/// Database or session failures.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub async fn logout(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    if let Some(account) = customer.0 {
        forget_devices(&account).await?;
        close(&session)?;
        forget_visitor();
        tracing::info!(customer = %account.id, "customer signed out");
    }
    Ok(see(&routes::login_url()).without_cookie(REMEMBER_COOKIE))
}

/// The register page.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn show_register(session: Session) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::Register, &session).await?;
    let texts = translator().await?;
    let form = shop.page.common.form.clone();
    let set = field_set_for(&shop.page.store).await?.for_shopper(false);
    let block = address_block(
        &shop.page.store,
        &shop.page.locale,
        Context::CustomerInsert,
        &form,
        &BTreeMap::new(),
        None,
        "storefront-register",
    )
    .await?;
    let own = Map::from_iter([
        ("auth_urls".to_string(), routes::auth_urls()),
        (
            "fields".to_string(),
            Value::Array(profile_fields(&set, &form, &BTreeMap::new(), &texts)),
        ),
        ("address_block".to_string(), block),
        (
            "customFields".to_string(),
            Value::Array(custom_field_views(None, &form, &texts).await?),
        ),
        ("captcha_html".to_string(), captcha_html(REGISTER).await?),
    ]);
    let spec = ScreenSpec {
        screen: ScreenId::Register,
        title: shop.t("customer.title_register").await,
        route: "customer.register",
        url: routes::register_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    private_screen(shop, spec, own).await
}

/// Registers a customer of the store of this domain and signs them in.
///
/// # Errors
///
/// Database, queue or session failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn register(session: Session, request: Request) -> laravel::Result<Response> {
    let posted = Posted::read(&request)?;
    let locale = page_locale(&session).await?;
    let texts = translator().await?;
    let mut form = posted.typed().await?;
    if !passes_captcha(REGISTER, &posted, &request, &texts, &mut form).await? {
        return Ok(again(&session, &form, &routes::register_url()));
    }
    let input = CustomerSave {
        profile: posted.profile(),
        address: posted.address(),
        custom_fields: posted.custom_fields(),
        password: Some(posted.password("password")),
        password_confirmation: Some(posted.password("password_confirmation")),
        password_hash: None,
        locale: locale.clone(),
    };
    let context = WriteContext::shopper(routes::store(), None);
    let id = match save(&context, None, &input).await? {
        Ok(id) => id,
        Err(problems) => {
            let form = posted.refused(&problems).await?;
            return Ok(again(&session, &form, &routes::register_url()));
        }
    };
    let account = find_account(&id).await?.ok_or_else(|| laravel::abort(404))?;
    if let Err(error) = greet(&account, &locale).await {
        // WHY not refused: the account exists now; a message that could not be queued must not turn it into an error.
        laravel::report(error);
    }
    flash(&session, "success", texts.get("customer.register_success", &[]));
    enter(&session, &account, false, &texts, None).await
}

/// The page asking for the address of a forgotten password.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn show_forgot(session: Session) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::Forgot, &session).await?;
    let own = Map::from_iter([
        ("auth_urls".to_string(), routes::auth_urls()),
        ("mail_is_on".to_string(), json!(mail_is_on(&shop.page.store).await?)),
        ("captcha_html".to_string(), captcha_html(FORGOT).await?),
    ]);
    let spec = ScreenSpec {
        screen: ScreenId::Forgot,
        title: shop.t("customer.password_forgot").await,
        route: "customer.forgot",
        url: routes::forgot_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    private_screen(shop, spec, own).await
}

/// Asks for a link to choose a new password. The answer is the same whether or not the address has an account; only a
/// store that sends no mail says so.
///
/// # Errors
///
/// Queue or database failures.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn forgot(session: Session, request: Request) -> laravel::Result<Response> {
    let posted = Posted::read(&request)?;
    let locale = page_locale(&session).await?;
    let texts = translator().await?;
    let email = posted.text("email").trim().to_string();
    if crate::shop_admin::domain::problems::optional_email(&email, 150).is_err() || email.is_empty() {
        let mut form = posted.typed().await?;
        form.refuse("email", texts.get("admin.catalog.rule.not_email", &[]));
        return Ok(again(&session, &form, &routes::forgot_url()));
    }
    if !mail_is_on(&routes::store()).await? {
        flash(&session, "error", texts.get("customer.mail_off", &[]));
        return Ok(see(&routes::forgot_url()));
    }
    let mut form = posted.typed().await?;
    if !passes_captcha(FORGOT, &posted, &request, &texts, &mut form).await? {
        return Ok(again(&session, &form, &routes::forgot_url()));
    }
    SendResetLink { email, locale }.dispatch().await?;
    flash(&session, "success", texts.get("customer.reset_link_sent", &[]));
    Ok(see(&routes::forgot_url()))
}

/// The page choosing a new password, opened from the link. It tells no other site its address, which carries the key.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn show_reset(session: Session, Params(token): Params<String>) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::Reset, &session).await?;
    let spec = ScreenSpec {
        screen: ScreenId::Reset,
        title: shop.t("customer.password_reset").await,
        route: "customer.password_reset",
        url: routes::forgot_url(),
        suffixed: true,
        trail: Vec::new(),
    };
    let own = Map::from_iter([
        ("token".to_string(), json!(token)),
        ("auth_urls".to_string(), routes::auth_urls()),
    ]);
    Ok(private_screen(shop, spec, own)
        .await?
        .with_header("referrer-policy", "no-referrer"))
}

/// Sets the new password. An active customer is signed in; a locked one keeps the new password and stays locked.
///
/// # Errors
///
/// Database or session failures.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn reset(session: Session, request: Request) -> laravel::Result<Response> {
    let posted = Posted::read(&request)?;
    page_locale(&session).await?;
    let texts = translator().await?;
    let token = posted.text("token");
    let outcome = password_reset::reset(
        &posted.text("email"),
        &token,
        &posted.password("password"),
        &posted.password("password_confirmation"),
    )
    .await?;
    let account = match outcome {
        Ok(account) => account,
        Err(refusal) => {
            let form = match refusal {
                ResetRefusal::Password(problems) => posted.refused(&problems).await?,
                ResetRefusal::Invalid => {
                    let mut form = posted.typed().await?;
                    form.refuse("email", texts.get("customer.reset_invalid", &[]));
                    form
                }
            };
            return Ok(again(&session, &form, &routes::reset_url(&token)));
        }
    };
    flash(&session, "success", texts.get("customer.password_changed", &[]));
    // WHY: they come from the message, not from the page they were heading to when they forgot the password.
    session.forget(INTENDED_SESSION_KEY);
    if account.is_active() {
        return enter(&session, &account, false, &texts, None).await;
    }
    Ok(see(&routes::login_url()))
}

/// The page asking a signed-in customer to confirm their address (A07).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn show_verify(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    let account = customer.account()?;
    let shop = prepare(ScreenId::Verify, &session).await?;
    if !must_confirm(&account, &shop.page.store).await? {
        return Ok(see(&routes::account_url()));
    }
    let own = Map::from_iter([
        (
            "customer".to_string(),
            json!({ "id": account.id, "name": account.name(), "email": account.email }),
        ),
        ("auth_urls".to_string(), routes::auth_urls()),
    ]);
    let spec = ScreenSpec {
        screen: ScreenId::Verify,
        title: shop.t("customer.verify_email.title_page").await,
        route: "customer.verify",
        url: routes::verify_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    private_screen(shop, spec, own).await
}

/// Sends the confirmation link again.
///
/// # Errors
///
/// Queue failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn resend_verification(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    let account = customer.account()?;
    let locale = page_locale(&session).await?;
    let texts = translator().await?;
    if must_confirm(&account, &routes::store()).await? {
        if may_send(&account.id).await? {
            SendVerificationLink {
                customer_id: account.id,
                locale,
            }
            .dispatch()
            .await?;
        }
        // WHY the same answer when the limit is reached: the link sent a moment ago still works.
        flash(&session, "success", texts.get("customer.verify_email.msg_sent", &[]));
    }
    Ok(see(&routes::verify_url()))
}

/// Query of a confirmation link.
#[laravel::query]
pub struct LinkQuery {
    /// Unix time the link stops working.
    #[default]
    expires: i64,
    /// Signature.
    #[default]
    signature: String,
}

/// Opens a confirmation link: works in any browser, signed in or not, and signs nobody in.
///
/// # Errors
///
/// `401` for a wrong or old link; database failures.
///
/// AI-DLC: unit storefront · story US-LW-email-verify-signed-link
pub async fn verify(
    session: Session,
    customer: CurrentCustomer,
    Params((id, token)): Params<(String, String)>,
    Query(query): Query<LinkQuery>,
) -> laravel::Result<Response> {
    let link = VerificationLink {
        id,
        token,
        expires: query.expires,
        signature: query.signature,
    };
    let signed_in = customer.0.as_ref().map(|account| account.id.as_str());
    page_locale(&session).await?;
    let texts = translator().await?;
    match confirm(&link, signed_in).await? {
        Verification::Unauthorized => Err(laravel::abort(401)),
        Verification::Invalid => {
            flash(&session, "error", texts.get("customer.verify_email.link_invalid", &[]));
            Ok(see(&routes::home_url()))
        }
        Verification::Confirmed => {
            flash(
                &session,
                "success",
                texts.get("customer.verify_email.verify_success", &[]),
            );
            Ok(see(&if signed_in.is_some() {
                routes::account_url()
            } else {
                routes::login_url()
            }))
        }
    }
}
