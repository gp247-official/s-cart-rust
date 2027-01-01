//! Who a bearer token belongs to. The guard only recognizes: whether a route needs somebody signed in is up to the route.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-token-lifetime
// @aidlc-story US-CMP-api-admin-password-revokes-sessions
// @aidlc-adr ADR-compat-foundation-api-token-model

use laravel::auth::{RequestGuard, Scopes};
use laravel::container::singleton;
use laravel::prelude::*;

use crate::admin_shell::infrastructure::models::AdminUser;
use crate::compat_foundation::application::api::sessions::{self, ApiAudience, ApiOwner, FoundSession};
use crate::compat_foundation::application::change_origin::ChangeOrigin;

/// The recognized caller, for the middleware and handlers that follow.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-throttle-per-account
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiCaller {
    /// Whose API the token opens.
    pub audience: ApiAudience,
    /// Account id.
    pub owner_id: String,
    /// Session of the token.
    pub session_id: String,
}

impl From<&AdminUser> for ApiOwner {
    /// The administrator as an owner of tokens.
    fn from(user: &AdminUser) -> Self {
        Self {
            audience: ApiAudience::Admin,
            id: user.id.clone(),
            password_hash: user.password.as_str().to_owned(),
        }
    }
}

/// Notes who sent `request`: for the limit, the routes about the account itself, and the list of sessions.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
pub async fn recognized(request: &mut Request, session: &FoundSession, owner: ApiOwner) {
    sessions::touch(session).await;
    ChangeOrigin::made_by(owner.audience.as_str(), &owner.id);
    let scopes: Scopes = [owner.audience.as_str()].into_iter().collect();
    let extensions = request.extensions_mut();
    extensions.insert(scopes);
    extensions.insert(ApiCaller {
        audience: owner.audience,
        owner_id: owner.id.clone(),
        session_id: session.id.clone(),
    });
    extensions.insert(owner);
}

/// The administrators' guard: an active account whose password is still the one the token was issued with.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
#[singleton]
pub struct AdminApiGuard;

impl RequestGuard for AdminApiGuard {
    type User = AdminUser;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<AdminUser>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };
        let Some(session) = sessions::find(ApiAudience::Admin, token).await? else {
            return Ok(None);
        };
        let user = AdminUser::query()
            .filter(AdminUser::id.eq(&session.owner_id))
            .use_write_connection()
            .first()
            .await?;
        let Some(user) = user.filter(AdminUser::is_active) else {
            return Ok(None);
        };
        if !session.accepts(&ApiOwner::from(&user))? {
            return Ok(None);
        }
        let owner = ApiOwner::from(&user);
        recognized(request, &session, owner).await;
        Ok(Some(user))
    }
}
