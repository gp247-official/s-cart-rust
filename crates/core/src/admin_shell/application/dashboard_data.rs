//! Figures of the dashboard widgets: a crate that registers a widget may add where its figures come from; the dashboard
//! loads them after the page, for the widgets the administrator may open only (ADR-admin-shell-dashboard-widget-data).
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-005
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-adr ADR-admin-shell-dashboard-widget-data

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use laravel::config::Config;
use serde_json::Value;

use crate::admin_shell::application::store_scoped::AdminStore;

/// Future a loader returns.
pub type WidgetFuture = Pin<Box<dyn Future<Output = laravel::Result<Value>> + Send>>;

/// Where the figures of a dashboard widget come from.
///
/// AI-DLC: unit admin-shell · story US-AUI-005
#[derive(Clone, Copy)]
pub struct WidgetData {
    /// Key of the widget.
    pub widget: &'static str,
    /// Reads the figures of the stores the administrator works on: a loader must not show those of another store.
    pub load: fn(AdminStore) -> WidgetFuture,
}

/// Loaders declared by every crate.
#[derive(Clone, Default)]
struct WidgetLoaders(Arc<Vec<WidgetData>>);

/// Registers where the figures of a dashboard widget come from; call it in a provider's `config` hook. Of two for one
/// widget the later counts.
///
/// AI-DLC: unit admin-shell · story US-AUI-005
pub fn widget_data(config: &mut Config, data: WidgetData) {
    let mut loaders = config.get::<WidgetLoaders>().cloned().unwrap_or_default();
    let list = Arc::make_mut(&mut loaders.0);
    list.retain(|known| known.widget != data.widget);
    list.push(data);
    config.set(loaders);
}

/// Longest time a loader may take: a slow one (a plugin asking another server) must not keep the others waiting for long.
const LOAD_TIME: Duration = Duration::from_secs(10);

/// The figures of `widgets` that have some, by widget. One that cannot be read, or not in time, is reported and `null`: the
/// others show.
///
/// AI-DLC: unit admin-shell · story US-AUI-005
pub async fn figures(widgets: &[String], scope: &AdminStore) -> BTreeMap<String, Value> {
    let loaders = laravel::config().get::<WidgetLoaders>().cloned().unwrap_or_default();
    let mut found = BTreeMap::new();
    for data in loaders
        .0
        .iter()
        .filter(|data| widgets.iter().any(|key| key == data.widget))
    {
        let loaded = tokio::time::timeout(LOAD_TIME, (data.load)(scope.clone()))
            .await
            .unwrap_or_else(|_| {
                Err(laravel::Error::msg(format!(
                    "the figures of the widget {} took too long",
                    data.widget
                )))
            });
        let value = loaded.unwrap_or_else(|error| {
            laravel::report(error);
            Value::Null
        });
        found.insert(data.widget.to_string(), value);
    }
    found
}
