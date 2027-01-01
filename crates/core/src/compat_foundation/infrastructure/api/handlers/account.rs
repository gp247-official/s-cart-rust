//! `/api/v2/core`: signing an administrator in and out, renewing tokens, who is signed in and from where.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-login-throttle
// @aidlc-story US-CMP-api-refresh-token-rotation
// @aidlc-story US-CMP-api-session-management
// @aidlc-adr ADR-compat-foundation-api-token-model

use laravel::db;
use laravel::hash::Password;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde_json::{Value, json};

use crate::admin_shell::application::admin_sign_in::{SignInRefusal, check_credentials};
use crate::admin_shell::application::authentication::wait_seconds;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::compat_foundation::application::api::config::ApiConfig;
use crate::compat_foundation::application::api::failure::ApiFailure;
use crate::compat_foundation::application::api::sessions::{self, ApiAudience, ApiClient, ApiOwner, iso_time};
use crate::compat_foundation::infrastructure::api::guard::ApiCaller;

/// What an application sends to sign an administrator in.
#[laravel::input]
#[validate(anyone)]
pub struct SignIn {
    #[validate(required, max_length(100))]
    username: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember_me: bool,
    #[serde(default)]
    with_refresh: bool,
    #[validate(max_length(100))]
    device_name: Option<String>,
}

/// What an application sends to renew its tokens.
#[laravel::input]
#[validate(anyone)]
pub struct Renewal {
    #[validate(required, max_length(200))]
    refresh_token: String,
}

impl Renewal {
    /// The refresh token sent.
    pub fn token(&self) -> &str {
        &self.refresh_token
    }
}

/// `data` as the API answers it.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub fn data(value: impl serde::Serialize) -> Json<Value> {
    Json(json!({ "data": value }))
}

/// Tokens, which nobody on the way may keep.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
pub fn tokens(value: impl serde::Serialize) -> Response {
    data(value).into_response().with_header("cache-control", "no-store")
}

/// `POST /login`.
///
/// # Errors
///
/// `401`, `429`, `403 password_change_required`, field errors; cache or database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-login-throttle
pub async fn login(input: ValidRequest<SignIn>) -> laravel::Result<Response> {
    let ip = input.request().ip().to_string();
    let user_agent = input.request().header("user-agent").unwrap_or_default().to_owned();
    let user = match check_credentials(&input.username, &input.password, &ip, &user_agent).await? {
        Ok(user) => user,
        Err(SignInRefusal::Failed) => return Err(ApiFailure::UNAUTHENTICATED.into_error()),
        Err(SignInRefusal::Throttled(wait)) => {
            return Err(ApiFailure::TOO_MANY_SIGN_INS
                .into_error()
                .with_header("retry-after", wait_seconds(wait).to_string()));
        }
    };
    if user.must_change_password() {
        return Err(ApiFailure::PASSWORD_CHANGE.into_error());
    }
    let client = ApiClient {
        name: input.device_name.clone(),
        ip,
        user_agent,
    };
    let life = laravel::config()
        .section::<ApiConfig>()
        .admin_life(input.remember_me, input.with_refresh);
    let issued = sessions::open(&ApiOwner::from(&user), &client, life).await?;
    tracing::info!(admin = %user.id, session = %issued.session_id, "administrator signed in through the API");
    Ok(tokens(issued))
}

/// `POST /refresh`.
///
/// # Errors
///
/// `401 refresh_token_invalid`, `401 refresh_token_reused`, `409 refresh_in_progress`, `401` for a locked account, `403
/// password_change_required`; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-refresh-token-rotation
pub async fn refresh(Valid(input): Valid<Renewal>) -> laravel::Result<Response> {
    let life = laravel::config().section::<ApiConfig>().renewed_access();
    let owner = async |id: &str| {
        let user = AdminUser::first_where(AdminUser::id.eq(id))
            .await?
            .filter(AdminUser::is_active);
        if user.as_ref().is_some_and(AdminUser::must_change_password) {
            // WHY an error: it undoes the exchange, so the token works again once the new password is chosen elsewhere.
            return Err(ApiFailure::PASSWORD_CHANGE.into_error());
        }
        Ok(user.as_ref().map(ApiOwner::from))
    };
    match sessions::refresh(ApiAudience::Admin, &input.refresh_token, life, owner).await? {
        Ok(issued) => Ok(tokens(issued)),
        Err(refusal) => Err(refusal.into_error()),
    }
}

/// The session of the token, on a route behind the sign-in.
///
/// # Errors
///
/// `401` on a route that let nobody in particular through.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
pub fn caller(request: &Request) -> laravel::Result<ApiCaller> {
    request
        .extension::<ApiCaller>()
        .cloned()
        .ok_or_else(|| ApiFailure::UNAUTHENTICATED.into_error())
}

/// `POST /logout`: signs the session of the token out.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
pub async fn logout(request: Request) -> laravel::Result<Json<Value>> {
    let caller = caller(&request)?;
    let revoked = sessions::revoke(caller.audience, &caller.owner_id, &caller.session_id).await?;
    Ok(data(json!({ "revoked": revoked })))
}

/// `GET /info`: the administrator signed in and the slugs of their roles.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub async fn info(Authenticated(user): Authenticated<AdminUser>) -> laravel::Result<Json<Value>> {
    let id = user.id.as_str();
    let roles = db::query!(
        "SELECT r.slug FROM gp247_admin_role r JOIN gp247_admin_role_user ru ON ru.role_id = r.id
         WHERE ru.user_id = {id} ORDER BY r.slug"
    )
    .select_as::<String>()
    .await?;
    let time = |at: Option<laravel::time::Timestamp>| at.and_then(|at| iso_time(at.as_second()));
    Ok(data(json!({
        "id": user.id,
        "username": user.username,
        "name": user.name,
        "email": user.email,
        "avatar": user.avatar,
        "status": user.status,
        "roles": roles,
        "created_at": time(user.created_at),
        "updated_at": time(user.updated_at),
    })))
}

/// `GET /sessions`: where the owner of the token is signed in.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
pub async fn list_sessions(request: Request) -> laravel::Result<Json<Value>> {
    let caller = caller(&request)?;
    let owner = request
        .extension::<ApiOwner>()
        .ok_or_else(|| ApiFailure::UNAUTHENTICATED.into_error())?;
    Ok(data(sessions::list(owner, &caller.session_id).await?))
}

/// `DELETE /sessions/{id}`: signs one of the sessions of the owner of the token out.
///
/// # Errors
///
/// `404` for a session that is not theirs or is over; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
pub async fn revoke_session(Params(id): Params<String>, request: Request) -> laravel::Result<Json<Value>> {
    let caller = caller(&request)?;
    // WHY: PostgreSQL refuses a text with this character, and no id has one.
    if id.contains('\0') || !sessions::revoke(caller.audience, &caller.owner_id, &id).await? {
        return Err(ApiFailure::NOT_FOUND.into_error());
    }
    Ok(data(json!({ "revoked": true })))
}
