//! The check that no route of API v2 slips past its gates, called by the tests of every application on its real routes.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-package-route-registration
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-adr ADR-compat-foundation-api-route-seam

use std::any::type_name;

use laravel::routing::{RouteInfo, RouteTable};

use super::admin_gate::{api_administrator, api_screen_permission};
use super::errors::is_api_path;
use super::gates::{api_flood_gate, api_known_application, api_limit, api_signed_in, api_switched_on, api_write_limit};
use super::mount::{API_PREFIX, CORE_PREFIX, FRONT_PREFIX};
use crate::api_sync::infrastructure::event_gate::api_event_reader;

/// Routes of the administrators' API that sign somebody in, so nobody can be signed in yet.
const SIGN_IN: [&str; 2] = ["/login", "/refresh"];
/// Routes about the administrator's own account.
const OWN_ACCOUNT: [&str; 4] = ["/logout", "/info", "/sessions", "/sessions/{id}"];

/// The event log, open to whoever may open the screen of one of its kinds and kept to those kinds.
const EVENTS: &str = "/events";

/// Routes of the shop's API about the customer signed in, besides those below [`MEMBER`].
const CUSTOMER: [&str; 2] = ["/logout", "/info"];
/// Routes of the shop's API that belong to a customer.
const MEMBER: &str = "/member/";

/// Routes of API v2 lacking a gate, each with what it lacks; empty when all is well.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-package-route-registration
pub fn unguarded_api_routes(routes: &RouteTable) -> Vec<String> {
    routes
        .iter()
        .filter(|route| is_api_path(&route.uri))
        .flat_map(|route| {
            required(&route.uri)
                .into_iter()
                .filter(|gate| !route.middleware.iter().any(|name| name == gate))
                .map(|gate| format!("{} lacks {gate}", shown(route)))
        })
        .collect()
}

/// A route as `route:list` shows it.
fn shown(route: &RouteInfo) -> String {
    format!("{} {}", route.methods.join("|"), route.uri)
}

/// The gates the route at `uri` must have.
fn required(uri: &str) -> Vec<&'static str> {
    let mut gates = vec![
        type_name::<api_flood_gate>(),
        type_name::<api_switched_on>(),
        type_name::<api_limit>(),
        type_name::<api_known_application>(),
    ];
    let front = uri
        .strip_prefix(API_PREFIX)
        .and_then(|rest| rest.strip_prefix(FRONT_PREFIX));
    if front.is_some_and(|rest| CUSTOMER.contains(&rest) || rest.starts_with(MEMBER)) {
        gates.push(type_name::<api_signed_in>());
    }
    let core = uri
        .strip_prefix(API_PREFIX)
        .and_then(|rest| rest.strip_prefix(CORE_PREFIX));
    let Some(rest) = core.filter(|rest| !SIGN_IN.contains(rest)) else {
        return gates;
    };
    gates.push(type_name::<api_administrator>());
    if rest == EVENTS {
        gates.push(type_name::<api_event_reader>());
    } else if !OWN_ACCOUNT.contains(&rest) {
        gates.push(type_name::<api_screen_permission>());
        gates.push(type_name::<api_write_limit>());
    }
    gates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_of_the_administrators_needs_a_permission_unless_it_is_their_own_account() {
        assert_eq!(required("/api/v2/front/meta").len(), 4);
        assert_eq!(required("/api/v2/front/login").len(), 4);
        assert_eq!(required("/api/v2/front/logout").len(), 5);
        assert_eq!(required("/api/v2/front/member/address/{id}").len(), 5);
        assert_eq!(required("/api/v2/core/login").len(), 4);
        assert_eq!(required("/api/v2/core/info").len(), 5);
        assert_eq!(required("/api/v2/core/order/list").len(), 7);
        assert_eq!(required("/api/v2/core/loginx").len(), 7);
        assert!(required("/api/v2/core/events").contains(&type_name::<api_event_reader>()));
        assert!(required("/api/v2/core/events/x").contains(&type_name::<api_screen_permission>()));
    }
}
