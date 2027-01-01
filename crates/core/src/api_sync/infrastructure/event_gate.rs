//! Who may read the event log: whoever may open the screen of at least one kind of event, and then only those kinds.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-read
// @aidlc-story US-RBAC-api-route-permission

use laravel::auth::Auth;
use laravel::http::{Next, Request, Response, middleware};

use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::api_sync::application::events::known_types;
use crate::compat_foundation::infrastructure::api::admin_gate::refused;
use crate::rbac::application::access::AdminAccess;
use crate::rbac::domain::decision::{Decision, Reason};

/// The kinds of events the administrator of a request may read.
#[derive(Debug, Clone, Default)]
pub struct ReadableEvents(pub Vec<&'static str>);

/// The kinds `user` may read, those whose screen they may open; else why not.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-read
pub async fn readable_events(
    access: &AdminAccess,
    user: Option<&AdminUser>,
) -> laravel::Result<Result<ReadableEvents, Reason>> {
    let kinds = known_types();
    let (mut open, mut shut): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    let mut why = Reason::NoPermission;
    let mut readable = ReadableEvents::default();
    for kind in kinds.iter() {
        if !open.contains(&kind.screen) && !shut.contains(&kind.screen) {
            let path = AdminPath::parse(kind.screen).ok();
            match access.check(user, "GET", path.as_ref(), None).await? {
                Decision::Deny(reason) => {
                    why = reason;
                    shut.push(kind.screen);
                }
                Decision::Allow(_) => open.push(kind.screen),
            }
        }
        if open.contains(&kind.screen) {
            readable.0.push(kind.name);
        }
    }
    Ok(if readable.0.is_empty() { Err(why) } else { Ok(readable) })
}

/// Lets an administrator through who may read some kind of event, and binds those kinds and the store they work on.
///
/// # Errors
///
/// Database failures. A refusal is an answer, not an error, so the log knows it was announced already.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-read
#[middleware]
pub async fn api_event_reader(auth: Auth<AdminUser>, mut request: Request, next: Next) -> laravel::Result<Response> {
    let user = auth.user().await?;
    let access = AdminAccess::for_user(user.as_ref()).await?;
    let readable = match readable_events(&access, user.as_ref()).await? {
        Ok(readable) => readable,
        Err(why) => return Ok(refused(&request, user.as_ref(), &why).await),
    };
    request.extensions_mut().insert(readable);
    request.extensions_mut().insert(AdminStore::root());
    Ok(next.run(request).await)
}
