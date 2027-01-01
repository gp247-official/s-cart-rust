//! The one way to add a route to API v2. A crate says who the route is for; the switches, the limits, the sign-in, the
//! permission and the log come with it, so none of them can be forgotten.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-package-route-registration
// @aidlc-story US-CMP-api-conditional-get
// @aidlc-adr ADR-compat-foundation-api-route-seam

use laravel::auth::{Authenticate, RequestGuard};
use laravel::container::Registrar;
use laravel::http::middleware::CacheHeaders;
use laravel::routing::Router;

use super::admin_gate::{api_administrator, api_screen_permission};
use super::gates::{
    api_flood_gate, api_known_application, api_limit, api_shared_cache, api_signed_in, api_switched_on, api_write_limit,
};
use super::guard::AdminApiGuard;
use crate::api_sync::infrastructure::event_gate::api_event_reader;
use crate::compat_foundation::application::api::config::ApiConfig;
use crate::compat_foundation::application::api::switches::{CORE, FRONT};
use crate::rbac::domain::api_access::ApiRouteAccess;

/// Prefix the framework gives every API route.
pub const API_PREFIX: &str = "/api";
/// Prefix of this version of the API.
pub const VERSION_PREFIX: &str = "/v2";
/// Routes of the administrators, below the version.
pub const CORE_PREFIX: &str = "/v2/core";
/// Routes of the shop's visitors and customers, below the version.
pub const FRONT_PREFIX: &str = "/v2/front";

/// Where a crate adds its API routes, sorted by who may call them.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-package-route-registration
pub struct ApiRouter<'r>(&'r mut Router);

impl ApiRouter<'_> {
    /// Routes under `/api/v2/front` that need nobody signed in.
    pub fn front(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.0
            .prefix(FRONT_PREFIX)
            .middleware(api_flood_gate)
            .middleware(api_switched_on(FRONT))
            .middleware(CacheHeaders::new().private().no_cache().etag())
            .middleware(api_limit)
            .middleware(api_known_application)
            .group(routes);
        self
    }

    /// Routes under `/api/v2/front` that know the customer `G` recognizes, and answer a visitor without a token too.
    pub fn customer_or_guest<G: RequestGuard + 'static>(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.0
            .prefix(FRONT_PREFIX)
            .middleware(api_flood_gate)
            .middleware(api_switched_on(FRONT))
            .middleware(CacheHeaders::new().private().no_cache().etag())
            .middleware(Authenticate::via::<G>().optional())
            .middleware(api_limit)
            .middleware(api_known_application)
            .group(routes);
        self
    }

    /// Routes under `/api/v2/front` of the customer `G` recognizes.
    pub fn customer<G: RequestGuard + 'static>(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.customer_or_guest::<G>(|route| {
            route.middleware(api_signed_in).group(routes);
        })
    }

    /// Routes under `/api/v2/front` that answer every visitor the same, so a shared cache may keep the answers for as long as
    /// `GP247_API_PUBLIC_MAX_AGE` says.
    pub fn public(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.front(|route| {
            route.middleware(api_shared_cache).group(routes);
        })
    }

    /// Routes under `/api/v2/core` standing for the admin screen of `access`: whoever may open the screen may read here, and
    /// whoever may change something on it may change it here, at the pace of one account.
    pub fn admin(&mut self, access: ApiRouteAccess, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.signed_in(|route| {
            route
                .middleware(api_screen_permission(access))
                .middleware(api_write_limit)
                .group(routes);
        })
    }

    /// The routes under `/api/v2/core` of the event log, which belongs to several screens.
    pub(crate) fn admin_events(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.signed_in(|route| {
            route.middleware(api_event_reader).group(routes);
        })
    }

    /// Routes under `/api/v2/core` about the administrator's own account, which need no permission.
    pub(crate) fn admin_account(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.signed_in(routes)
    }

    /// Routes under `/api/v2/core` that sign somebody in.
    pub(crate) fn admin_sign_in(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.core(routes)
    }

    /// Routes of the administrators' group.
    fn core(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.0
            .prefix(CORE_PREFIX)
            .middleware(api_flood_gate)
            .middleware(api_switched_on(CORE))
            .middleware(CacheHeaders::new().private().no_cache().etag())
            .middleware(Authenticate::via::<AdminApiGuard>().optional())
            .middleware(api_limit)
            .middleware(api_known_application)
            .group(routes);
        self
    }

    /// Routes of a signed-in administrator.
    fn signed_in(&mut self, routes: impl FnOnce(&mut Router)) -> &mut Self {
        self.core(|route| {
            route.middleware(api_administrator).group(routes);
        })
    }
}

/// Mounts the API routes of a crate or plugin; none while the server has the API off (`GP247_API_MODE=0`).
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-package-route-registration
pub fn mount_api(app: &mut Registrar, routes: impl FnOnce(&mut ApiRouter<'_>) + 'static) {
    if !app.config().section::<ApiConfig>().mode {
        return;
    }
    app.routing().api(|route| routes(&mut ApiRouter(route)));
}
