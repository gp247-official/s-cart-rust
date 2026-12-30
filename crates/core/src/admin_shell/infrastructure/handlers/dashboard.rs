//! Admin home page (US-AUI-005, US-UI-009): where administrators land after signing in, with the dashboard
//! widgets every installed crate registered and the administrator may open.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-005
// @aidlc-story US-UI-009
// @aidlc-story US-admin-shell-inertia-react-shell
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-adr ADR-admin-shell-inertia-page-bundling
// @aidlc-adr ADR-admin-shell-ui-slot-registry
// @aidlc-adr ADR-admin-shell-dashboard-widget-data

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use serde::Serialize;

use super::system_alerts::{AlertSummary, summary};
use crate::admin_shell::application::dashboard_data::figures;
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::domain::admin_path::AdminPath;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::application::access::AdminAccess;

/// A dashboard widget as the page lays it out: its React component and its width in grid columns.
#[derive(Debug, Serialize)]
struct DashboardWidget {
    key: String,
    component: String,
    width: u8,
}

/// Dashboard widgets the administrator behind `access` may open, in registry order.
fn visible_widgets(registry: &AdminRegistry, access: &AdminAccess) -> Vec<DashboardWidget> {
    registry
        .dashboard_widgets()
        .iter()
        .filter(|widget| AdminPath::parse(&widget.path).is_ok_and(|path| access.may_view(&path)))
        .map(|widget| DashboardWidget {
            key: widget.key.clone(),
            component: widget.component.clone(),
            width: widget.width,
        })
        .collect()
}

/// Dashboard of the admin, rendered from the core's own React page.
///
/// WHY: the widget list is cheap (no query); the figures of the widgets come after the page, so a slow one never delays it
/// (ADR-admin-shell-dashboard-widget-data).
///
/// # Errors
///
/// The registry cannot be resolved (a wiring error), or the administrator's grants cannot be read.
///
/// AI-DLC: unit admin-shell · story US-AUI-005
#[laravel::auth::page(home)]
pub async fn show(Authenticated(user): Authenticated<AdminUser>, scope: AdminStore) -> laravel::Result<Page> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let access = AdminAccess::for_user(Some(&user)).await?;
    let widgets = visible_widgets(&registry, &access);
    let administrator = access.can_view().is_some_and(|can| can.administrator);
    // WHY deferred: a check without a kept finding runs then, and must not hold the page.
    let alerts = inertia::defer(async move || -> laravel::Result<Option<AlertSummary>> {
        if administrator {
            summary().await.map(Some)
        } else {
            Ok(None)
        }
    })
    .rescue();
    // Only the widgets of this list: whoever may not open a screen does not get its figures either.
    let shown: Vec<(String, String)> = registry
        .dashboard_widgets()
        .iter()
        .filter(|widget| widgets.iter().any(|shown| shown.key == widget.key))
        .map(|widget| (widget.key.clone(), widget.path.clone()))
        .collect();
    let data = inertia::defer(async move || -> laravel::Result<_> {
        let mut open = Vec::new();
        for (key, path) in &shown {
            // WHY again: the list above is a convenience and asks no action fence; these are the data of the screen itself.
            let path = AdminPath::parse(path).ok();
            if access
                .check(Some(&user), "GET", path.as_ref(), None)
                .await?
                .is_allowed()
            {
                open.push(key.clone());
            }
        }
        Ok(figures(&open, &scope).await)
    })
    .group("figures")
    .rescue();
    Ok(inertia::render(
        "core::Dashboard",
        props! { "widgets" => widgets, "alertSummary" => alerts, "widgetData" => data },
    ))
}
