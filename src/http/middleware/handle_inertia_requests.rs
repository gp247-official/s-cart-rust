use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let mut shared = props! {
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        };
        shared.extend(gp247_core::admin_shell::share_admin(request).await?);
        Ok(shared)
    }

    fn error_page(&self) -> Option<&str> {
        Some("core::Error")
    }
}
