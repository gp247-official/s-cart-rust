//! Data an extension brings to its own hook partial, and which extension partials render for a store.
//!
//! A sandboxed template cannot query anything, so a plugin that shows its own data on a screen (the reviews of a
//! product) registers a [`HookDataProvider`] with its partial. Before a screen renders, the gateway drops the
//! partials of extensions that do not run for the store, asks the remaining providers for their data (each one
//! bounded by a timeout) and hands each partial only its own `hook_data`. A provider that fails or is too slow
//! costs only its partial: the page still renders.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-storefront-hook
// @aidlc-story US-TPL-storefront-plugin-hooks
// @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use gp247_core::kernel::{Locale, StoreId};
use gp247_core::plugin_manager::application::active::ActiveSnapshot;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use laravel::prelude::Session;

use super::extensions::LockedExtensions;

/// Future a [`HookDataProvider`] answers with.
pub type HookDataFuture<'a> = Pin<Box<dyn Future<Output = laravel::Result<serde_json::Value>> + Send + 'a>>;

/// What a provider knows about the screen being rendered.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
#[derive(Clone)]
pub struct HookDataInput {
    /// Store of the request.
    pub store: StoreId,
    /// Language of the page.
    pub locale: Locale,
    /// Hook name.
    pub hook: String,
    /// The screen value the hook passes on (`product` for `shop_product_detail_bottom`).
    pub value: serde_json::Value,
    /// The visitor's session, when the handler passed it on.
    pub session: Option<Session>,
    /// Query parameters of the page.
    pub query: BTreeMap<String, String>,
}

/// Builds the `hook_data` of one extension partial.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
pub trait HookDataProvider: Send + Sync + 'static {
    /// The data of the partial for `input`, as a JSON object; keys ending in `_html` print unescaped, so a provider
    /// only puts markup it built and escaped itself there.
    fn provide<'a>(&'a self, input: &'a HookDataInput) -> HookDataFuture<'a>;
}

/// Shared handle of a provider.
pub type SharedHookData = Arc<dyn HookDataProvider>;

/// Which hook partials render and the data each one receives.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
#[derive(Debug, Clone, Default)]
pub struct HookPlan {
    skipped: BTreeSet<(String, String)>,
    data: BTreeMap<(String, String), serde_json::Value>,
}

impl HookPlan {
    /// Whether the partial of `owner` on `hook` renders.
    pub fn renders(&self, hook: &str, owner: &str) -> bool {
        !self.skipped.contains(&(hook.to_string(), owner.to_string()))
    }

    /// The data of the partial of `owner` on `hook`, when its extension has a provider.
    pub fn data(&self, hook: &str, owner: &str) -> Option<&serde_json::Value> {
        self.data.get(&(hook.to_string(), owner.to_string()))
    }
}

/// What the gateway knows about the request when it plans hooks.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
pub struct PlanRequest<'a> {
    /// Store of the request (`None` outside a request: extension partials never render then).
    pub store: Option<&'a StoreId>,
    /// Running extensions (`None` without a plugin manager: extension partials never render then).
    pub snapshot: Option<&'a ActiveSnapshot>,
    /// Language of the page.
    pub locale: &'a Locale,
    /// The visitor's session.
    pub session: Option<&'a Session>,
    /// Query parameters of the page.
    pub query: &'a BTreeMap<String, String>,
    /// Longest a provider may take.
    pub timeout: Duration,
}

/// Plans the hook partials of a screen whose data is `data`: extension partials whose extension does not run for the
/// store are skipped, the others get their provider's data; a provider error, timeout or non-object answer skips
/// its partial.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
pub async fn plan_hooks(extensions: &LockedExtensions, data: &serde_json::Value, request: PlanRequest<'_>) -> HookPlan {
    let mut plan = HookPlan::default();
    let mut calls = Vec::new();
    for (hook, spec) in extensions.hooks.hooks() {
        let Some(value) = data.get(&spec.context_key) else {
            continue;
        };
        for partial in &spec.partials {
            let Some(extension) = &partial.extension else {
                continue;
            };
            let key = (hook.to_string(), partial.owner.clone());
            // WHY an unknown group never runs: fail closed, as for an extension the plugin manager does not know.
            let runs = match (request.store, request.snapshot, ExtensionGroup::parse(&extension.group)) {
                (Some(store), Some(snapshot), Some(group)) => snapshot.is_enabled(group, &extension.key, store),
                _ => false,
            };
            if !runs {
                plan.skipped.insert(key);
                continue;
            }
            let (Some(provider), Some(store)) = (extensions.hook_data.get(&key), request.store) else {
                continue;
            };
            let input = HookDataInput {
                store: store.clone(),
                locale: request.locale.clone(),
                hook: hook.to_string(),
                value: value.clone(),
                session: request.session.cloned(),
                query: request.query.clone(),
            };
            calls.push((key, provider.clone(), input));
        }
    }
    let timeout = request.timeout;
    let answers = join_all(
        calls
            .into_iter()
            .map(|(key, provider, input)| async move {
                let answer = tokio::time::timeout(timeout, async { provider.provide(&input).await }).await;
                (key, answer)
            })
            .collect(),
    )
    .await;
    for ((hook, owner), answer) in answers {
        match answer {
            Ok(Ok(value)) if value.is_object() => {
                plan.data.insert((hook, owner), value);
            }
            Ok(Ok(_)) => {
                tracing::warn!(hook, owner, "hook data is not an object; partial left out");
                plan.skipped.insert((hook, owner));
            }
            Ok(Err(error)) => {
                tracing::warn!(%error, hook, owner, "hook data failed; partial left out");
                plan.skipped.insert((hook, owner));
            }
            Err(_) => {
                tracing::warn!(hook, owner, ?timeout, "hook data timed out; partial left out");
                plan.skipped.insert((hook, owner));
            }
        }
    }
    plan
}

/// Runs `futures` concurrently on the current task (same request context) and returns their outputs in order.
async fn join_all<F: Future>(futures: Vec<F>) -> Vec<F::Output> {
    let mut pending: Vec<Option<Pin<Box<F>>>> = futures.into_iter().map(|f| Some(Box::pin(f))).collect();
    let mut outputs: Vec<Option<F::Output>> = pending.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut done = true;
        for (slot, output) in pending.iter_mut().zip(outputs.iter_mut()) {
            if let Some(future) = slot {
                match future.as_mut().poll(cx) {
                    Poll::Ready(value) => {
                        *output = Some(value);
                        *slot = None;
                    }
                    Poll::Pending => done = false,
                }
            }
        }
        if done { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    outputs.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn join_all_keeps_the_order_and_runs_concurrently() {
        let started = std::time::Instant::now();
        let outputs = join_all(vec![
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(60)).await;
                1
            }) as Pin<Box<dyn Future<Output = i32> + Send>>,
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(60)).await;
                2
            }),
            Box::pin(async { 3 }),
        ])
        .await;
        assert_eq!(outputs, [1, 2, 3]);
        assert!(
            started.elapsed() < Duration::from_millis(110),
            "{:?}",
            started.elapsed()
        );
        assert!(
            join_all(Vec::<Pin<Box<dyn Future<Output = i32> + Send>>>::new())
                .await
                .is_empty()
        );
    }

    #[test]
    fn an_empty_plan_renders_everything_without_data() {
        let plan = HookPlan::default();
        assert!(plan.renders("shop_product_detail_bottom", "ProductRating"));
        assert!(plan.data("shop_product_detail_bottom", "ProductRating").is_none());
    }
}
