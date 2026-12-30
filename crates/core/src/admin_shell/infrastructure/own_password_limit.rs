//! The limit of the forms that ask a signed-in administrator for their own password. Over it, the form says so and keeps
//! what was typed, instead of giving way to an error page.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-admin-login-throttle
// @aidlc-adr ADR-admin-shell-admin-authentication

use std::time::Duration;

use laravel::http::middleware::Throttle;
use laravel::http::{Middleware, Next};
use laravel::prelude::*;
use laravel::rate_limit::TooManyAttempts;
use laravel::validation::invalid;

use crate::admin_shell::application::authentication::wait_seconds;
use crate::admin_shell::application::translator::trans;

/// Refuses a form over the limit on its `current_password` field, with the seconds to wait.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
pub struct OwnPasswordLimit(Throttle);

impl OwnPasswordLimit {
    /// Limits the forms as `throttle` counts.
    pub(super) fn new(throttle: Throttle) -> Self {
        Self(throttle)
    }
}

impl Middleware for OwnPasswordLimit {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        // WHY: a client that asks for JSON reads the `429` and its `Retry-After`; only a person looks at a form.
        let form = !request.expects_json();
        let answer = self.0.handle(request, next).await;
        let refused = answer
            .as_ref()
            .err()
            .and_then(laravel::Error::downcast_ref::<TooManyAttempts>);
        let Some(refused) = refused.filter(|_| form) else {
            return answer;
        };
        let seconds = wait_seconds(Duration::from(refused.retry_after())).to_string();
        invalid!(current_password => trans("admin.own_password.too_many", &[("seconds", &seconds)]).await?);
    }
}
