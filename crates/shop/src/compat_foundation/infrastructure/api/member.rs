//! `/api/v2/front`: a customer signs in and out, opens an account, gets back into one, and changes what the site knows about
//! them. Every rule is that of the site's own pages: the same services check and write.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-customer-register
// @aidlc-story US-CMP-api-customer-password-recovery
// @aidlc-story US-CMP-api-customer-profile
// @aidlc-story US-CMP-api-customer-email-verification
// @aidlc-story US-CMP-api-session-management
// @aidlc-adr ADR-compat-foundation-api-token-model

use gp247_core::compat_foundation::application::api::config::ApiConfig;
use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::api::sessions::{self, ApiAudience, ApiClient, ApiOwner, IssuedTokens};
use gp247_core::compat_foundation::infrastructure::api::handlers::account::{Renewal, caller, data, tokens};
use gp247_core::kernel::{Locale, StoreId};
use laravel::hash::{self, Password};
use laravel::http::Response;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde_json::{Value, json};

use super::told::{self, FIELDS, refused, refused_field, sent, speak};
use crate::api_commerce::application::kept::join_guest;
use crate::api_commerce::infrastructure::work::CART_TOKEN;
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::customer::{self, CustomerRecord, CustomerSave, field_set_for};
use crate::shop_admin::domain::problems::optional_email;
use crate::storefront::application::captcha::{FORGOT, REGISTER, captcha_for};
use crate::storefront::application::customer_auth::account::{CustomerAccount, find_account};
use crate::storefront::application::customer_auth::password_reset::{self, ResetRefusal};
use crate::storefront::application::customer_auth::sign_in::{
    SignInRefusal, attempt, guessed, may_guess, note_sign_in,
};
use crate::storefront::application::customer_auth::verification::{may_send, must_confirm};
use crate::storefront::infrastructure::customer_jobs::{SendResetLink, SendVerificationLink, greet};
use crate::storefront::infrastructure::forms::Posted;
use crate::storefront::infrastructure::middleware::CurrentCustomer;
use crate::storefront::infrastructure::routes;

/// Longest name of a device.
const DEVICE_MAX: usize = 100;
/// Name the answer to a captcha is refused under, whatever the plugin calls its field.
const CAPTCHA: &str = "captcha_field";

/// What an application sends to sign a customer in.
#[laravel::input]
#[validate(anyone)]
pub struct SignIn {
    #[validate(required, max_length(150))]
    email: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember_me: bool,
    #[serde(default)]
    with_refresh: bool,
    #[validate(max_length(100))]
    device_name: Option<String>,
}

/// How a session is opened.
struct Opening {
    remember: bool,
    with_refresh: bool,
    device: Option<String>,
}

/// Too many tries; `Retry-After` tells how long to wait.
fn wait(seconds: u64) -> laravel::Error {
    ApiFailure::TOO_MANY_SIGN_INS
        .into_error()
        .with_header("retry-after", seconds.to_string())
}

/// What was in the cart of the guest who sent `request` goes into the cart of `account`; `null` when they had none. A failure is
/// reported: the customer is signed in all the same, and the guest's cart is still there.
async fn join_cart(account: &CustomerAccount, request: &Request) -> Value {
    let Some(token) = request.header(CART_TOKEN) else {
        return Value::Null;
    };
    match join_guest(token, &account.id, &routes::store()).await {
        Ok(joined) => json!(joined),
        Err(error) => {
            laravel::report(error);
            Value::Null
        }
    }
}

/// Opens a session for `account`, who called with `request`.
async fn open(account: &CustomerAccount, request: &Request, opening: Opening) -> laravel::Result<IssuedTokens> {
    let client = ApiClient {
        name: opening.device,
        ip: request.ip().to_string(),
        user_agent: request.header("user-agent").unwrap_or_default().to_owned(),
    };
    let life = laravel::config()
        .section::<ApiConfig>()
        .customer_life(opening.remember, opening.with_refresh);
    let issued = sessions::open(&ApiOwner::from(account), &client, life).await?;
    note_sign_in(&account.id).await?;
    tracing::info!(customer = %account.id, session = %issued.session_id, "customer signed in through the API");
    Ok(issued)
}

/// `POST /login`. A wrong password, an unknown address and a locked account get the same answer.
///
/// # Errors
///
/// `401`, `429`, field errors; cache or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
pub async fn login(input: ValidRequest<SignIn>) -> laravel::Result<Response> {
    let request = input.request();
    let (ip, agent) = (
        request.ip().to_string(),
        request.header("user-agent").unwrap_or_default(),
    );
    let account = match attempt(&input.email, &input.password, &ip, agent).await? {
        Ok(account) => account,
        Err(SignInRefusal::Failed) => return Err(ApiFailure::UNAUTHENTICATED.into_error()),
        Err(SignInRefusal::Throttled(seconds)) => return Err(wait(seconds)),
    };
    let opening = Opening {
        remember: input.remember_me,
        with_refresh: input.with_refresh,
        device: input.device_name.clone(),
    };
    let mut told = serde_json::to_value(open(&account, request, opening).await?)?;
    told["cart_merge"] = join_cart(&account, request).await;
    Ok(tokens(told))
}

/// `POST /refresh`.
///
/// # Errors
///
/// `401 refresh_token_invalid`, `401 refresh_token_reused`, `409 refresh_in_progress`, `401` for a locked account; database
/// failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-refresh-token-rotation
pub async fn refresh(Valid(input): Valid<Renewal>) -> laravel::Result<Response> {
    let life = laravel::config().section::<ApiConfig>().renewed_access();
    let owner = async |id: &str| {
        let account = find_account(id).await?;
        Ok(account
            .filter(CustomerAccount::is_active)
            .map(|account| ApiOwner::from(&account)))
    };
    match sessions::refresh(ApiAudience::Customer, input.token(), life, owner).await? {
        Ok(issued) => Ok(tokens(issued)),
        Err(refusal) => Err(refusal.into_error()),
    }
}

/// `GET /info`: the customer signed in.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub async fn info(customer: CurrentCustomer) -> laravel::Result<Json<Value>> {
    Ok(data(told::customer(&customer.account()?.id).await?))
}

/// Refuses `posted` when form `page` is guarded by a captcha and the answer sent with it is wrong.
///
/// # Errors
///
/// A field error; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-register
pub async fn check_captcha(page: &str, posted: &Posted, request: &Request) -> laravel::Result<()> {
    let Some(captcha) = captcha_for(&routes::store(), page).await? else {
        return Ok(());
    };
    let answer = posted.text(captcha.field());
    if captcha.accepts(&answer, &request.ip().to_string()).await {
        Ok(())
    } else {
        Err(refused_field(CAPTCHA, "customer.captcha_failed").await?)
    }
}

/// `POST /register`: opens an account in the store of this domain, with the rules of its register page, and signs it in.
///
/// # Errors
///
/// Field errors, the captcha of the page among them; database or queue failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-register
pub async fn register(request: Request) -> laravel::Result<Response> {
    let locale = speak(&request).await?;
    let posted = sent(&request)?;
    let device = posted.text("device_name");
    if device.chars().count() > DEVICE_MAX {
        let mut invalid = laravel::validation::InvalidInput::new();
        invalid.add(
            "device_name",
            format!("The device name has at most {DEVICE_MAX} characters."),
        );
        return Err(invalid.into());
    }
    check_captcha(REGISTER, &posted, &request).await?;
    let input = CustomerSave {
        profile: posted.profile(),
        address: posted.address(),
        custom_fields: posted.custom_fields_in(FIELDS),
        password: Some(posted.password("password")),
        password_confirmation: Some(posted.password("password_confirmation")),
        password_hash: None,
        locale: locale.clone(),
    };
    let context = WriteContext::shopper(routes::store(), None);
    let id = match customer::save(&context, None, &input).await? {
        Ok(id) => id,
        Err(problems) => return Err(refused(&problems).await?),
    };
    let account = find_account(&id).await?.ok_or_else(|| laravel::abort(404))?;
    if let Err(error) = greet(&account, &locale).await {
        // WHY not refused: the account exists now; a message that could not be queued must not turn it into an error.
        laravel::report(error);
    }
    let opening = Opening {
        remember: posted.ticked("remember_me"),
        with_refresh: posted.ticked("with_refresh"),
        device: Some(device),
    };
    let issued = open(&account, &request, opening).await?;
    let mut told = serde_json::to_value(issued)?;
    told["customer"] = told::profile(&account).await?;
    told["cart_merge"] = join_cart(&account, &request).await;
    Ok(tokens(told).with_status(201))
}

/// `POST /password/forgot`: sends a link to choose a new password. The answer never tells whether the address has an account.
///
/// # Errors
///
/// Field errors, the captcha of the page among them; queue or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-password-recovery
pub async fn forgot(request: Request) -> laravel::Result<Json<Value>> {
    let locale = speak(&request).await?;
    let posted = sent(&request)?;
    let email = posted.text("email").trim().to_owned();
    if email.is_empty() || optional_email(&email, 150).is_err() {
        return Err(refused_field("email", "admin.catalog.rule.not_email").await?);
    }
    check_captcha(FORGOT, &posted, &request).await?;
    SendResetLink { email, locale }.dispatch().await?;
    Ok(data(json!({ "sent": true })))
}

/// `POST /password/reset`: sets a new password with the token of the link, which ends every session. Nobody is signed in.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-password-recovery
pub async fn reset(request: Request) -> laravel::Result<Json<Value>> {
    speak(&request).await?;
    let posted = sent(&request)?;
    let email = posted.text("email").trim().to_owned();
    let token = posted.text("token");
    if email.is_empty() || optional_email(&email, 150).is_err() {
        return Err(refused_field("email", "admin.catalog.rule.not_email").await?);
    }
    if token.is_empty() {
        return Err(refused_field("token", "admin.catalog.rule.required").await?);
    }
    // WHY no count of tries per account: the token cannot be guessed at the few tries a minute one network has, and a count
    // would let anybody keep the owner from using a right one.
    let (password, again) = (posted.password("password"), posted.password("password_confirmation"));
    match password_reset::reset(&email, &token, &password, &again).await? {
        Ok(_) => Ok(data(json!({ "reset": true }))),
        Err(ResetRefusal::Password(problems)) => Err(refused(&problems).await?),
        Err(ResetRefusal::Invalid) => Err(refused_field("token", "customer.reset_invalid").await?),
    }
}

/// `POST /member/email/verify`: sends the link confirming the address again, when the store asks for it.
///
/// # Errors
///
/// Queue, cache or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-email-verification
pub async fn resend_verification(customer: CurrentCustomer, request: Request) -> laravel::Result<Json<Value>> {
    let account = customer.account()?;
    let locale = speak(&request).await?;
    let asked = must_confirm(&account, &routes::store()).await?;
    // WHY the same answer past the limit: the link sent a moment ago still works.
    if asked && may_send(&account.id).await? {
        SendVerificationLink {
            customer_id: account.id,
            locale,
        }
        .dispatch()
        .await?;
    }
    Ok(data(json!({ "sent": asked })))
}

/// `GET /member/profile`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-profile
pub async fn show_profile(customer: CurrentCustomer) -> laravel::Result<Json<Value>> {
    Ok(data(told::profile(&customer.account()?).await?))
}

/// `PUT /member/profile`: changes the fields the store asks its customers for. An optional field that was not sent keeps
/// its value; the address the customer signs in with and the group are not theirs to change.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-profile
pub async fn update_profile(customer: CurrentCustomer, request: Request) -> laravel::Result<Json<Value>> {
    let account = customer.account()?;
    let locale = speak(&request).await?;
    let posted = sent(&request)?;
    let record = record_of(&account).await?;
    let input = profile_input(&posted, &record, locale).await?;
    let context = WriteContext::shopper(store_of(&record), Some(record.id.clone()));
    if let Err(problems) = customer::save(&context, Some(&record.id), &input).await? {
        return Err(refused(&problems).await?);
    }
    Ok(data(told::profile(&account).await?))
}

/// The record of `account`.
pub(super) async fn record_of(account: &CustomerAccount) -> laravel::Result<CustomerRecord> {
    customer::find(&account.id, &None)
        .await?
        .ok_or_else(|| ApiFailure::UNAUTHENTICATED.into_error())
}

/// Store of `record`, whose rules its fields follow.
pub(super) fn store_of(record: &CustomerRecord) -> StoreId {
    StoreId::parse(&record.store_id).unwrap_or_else(|_| StoreId::root())
}

/// The profile `posted` over the one stored in `record`.
async fn profile_input(posted: &Posted, record: &CustomerRecord, locale: Locale) -> laravel::Result<CustomerSave> {
    let store = store_of(record);
    let set = field_set_for(&store).await?.for_shopper(true);
    let over = |field: &str, required: bool, stored: Option<&str>| posted.over(field, required, stored);
    let mut profile = posted.profile();
    profile.last_name = over("last_name", set.last_name.required, record.last_name.as_deref());
    let kana = set.name_kana.required;
    profile.first_name_kana = over("first_name_kana", kana, record.first_name_kana.as_deref());
    profile.last_name_kana = over("last_name_kana", kana, record.last_name_kana.as_deref());
    profile.phone = over("phone", set.phone.required, record.phone.as_deref());
    profile.company = over("company", set.company.required, record.company.as_deref());
    profile.birthday = over("birthday", set.birthday.required, record.birthday.as_deref());
    let sex = record.sex.map(|code| code.to_string());
    profile.sex = over("sex", set.sex.required, sex.as_deref());
    let address = super::address::address_over(
        posted,
        &store,
        &locale,
        crate::shop_address::domain::field::Context::CustomerEdit,
        &record.address(),
        record.address_meta.as_deref(),
    )
    .await?;
    Ok(CustomerSave {
        profile,
        address,
        custom_fields: posted.custom_fields_in(FIELDS),
        password: None,
        password_confirmation: None,
        password_hash: None,
        locale,
    })
}

/// `PUT /member/password`: changes the password of a customer who sends the current one. This session goes on; every other
/// one, on browsers and applications alike, is over.
///
/// # Errors
///
/// Field errors; `429`; cache or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-profile
pub async fn change_password(customer: CurrentCustomer, request: Request) -> laravel::Result<Json<Value>> {
    let account = customer.account()?;
    let session = caller(&request)?.session_id;
    speak(&request).await?;
    let posted = sent(&request)?;
    let current = posted.password("password_old");
    if current.as_str().is_empty() {
        return Err(refused_field("password_old", "customer.password_old_required").await?);
    }
    let ip = request.ip().to_string();
    may_guess(&account.id, &ip).await?.map_err(wait)?;
    let known = match &account.password {
        Some(stored) => hash::check(&current, stored).await,
        None => false,
    };
    if !known {
        return Err(refused_field("password_old", "customer.password_old_notcorrect").await?);
    }
    let (password, again) = (posted.password("password"), posted.password("password_confirmation"));
    if let Err(problems) = password_reset::change(&account, &password, &again, Some(&session)).await? {
        return Err(refused(&problems).await?);
    }
    guessed(&account.id, &ip).await?;
    Ok(data(json!({ "changed": true })))
}
