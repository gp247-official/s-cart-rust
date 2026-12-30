//! Extension points of orders for compiled plugins (ADR-shop-admin-order-status-durable-workflow decision 3,
//! ADR-shop-admin-order-payment-ledger-seam decision 3): hooks told about status changes — run after the commit in a
//! durable workflow, retried, so they must be idempotent — and the accounting-period guard of hand-entered money.
//! Registered in the configuration by a provider; empty by default.
// @aidlc-unit shop-admin
// @aidlc-story US-shop-admin-order-side-effects-durable
// @aidlc-story US-SADM-order-payment-ledger
// @aidlc-adr ADR-shop-admin-order-status-durable-workflow
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam

use std::sync::Arc;

use gp247_core::kernel::StoreId;
use laravel::config::Config;
use serde::{Deserialize, Serialize};

use crate::shop_admin::application::hooks::HookFuture;
use crate::shop_admin::domain::order::status::Settlement;

/// A status change as hooks receive it.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusChange {
    /// Order id.
    pub order_id: String,
    /// Store of the order.
    pub store_id: String,
    /// Status before.
    pub old: i32,
    /// Status after.
    pub new: i32,
    /// Entering or leaving Done, when it does.
    pub settlement: Option<Settlement>,
    /// Names this change for ever, however often its side effects run again: the key a hook gives to what must happen once
    /// (points, a commission, a call to another service), together with its own name and what it does.
    #[serde(default)]
    pub event: String,
}

/// An order just placed on the storefront, as hooks receive it.
///
/// AI-DLC: unit storefront · story US-SADM-003
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedOrder {
    /// Order id.
    pub id: String,
    /// Store of the order.
    pub store_id: String,
    /// Language the customer ordered in (blank when unknown).
    pub locale: String,
}

/// Told about every order status change, after the commit. A worker may stop after the hook did its work but before
/// the run recorded it, so the hook runs again: it must be idempotent (use `laravel::workflow::current_step().key()` as
/// the idempotency key of outside calls).
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
pub trait OrderStatusHook: Send + Sync + 'static {
    /// Stable key, shown when the hook fails and used as the step name.
    fn key(&self) -> &str;
    /// The status of an order changed (S-Cart PHP `gp247_event_order_update_status`).
    fn on_status_changed<'a>(&'a self, change: &'a StatusChange) -> HookFuture<'a, ()>;
    /// An order was placed on the storefront — or paid, when it waited for a payment gateway (S-Cart PHP plugin
    /// `endApp`); nothing by default.
    fn on_placed<'a>(&'a self, _order: &'a PlacedOrder) -> HookFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    /// The order entered or left Done (S-Cart PHP `gp247_order_success_finish` / `_unfinish`); nothing by default.
    fn on_settlement<'a>(&'a self, _change: &'a StatusChange, _settlement: Settlement) -> HookFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

/// Decides whether money may be entered by hand on a date (in S-Cart PHP, an accounting plugin);
/// payments confirmed by a gateway or a carrier never ask.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
pub trait LedgerPeriodGuard: Send + Sync + 'static {
    /// `false` when the accounting period of `paid_on` (`YYYY-MM-DD`) is closed for `store`.
    fn allows<'a>(&'a self, store: &'a StoreId, paid_on: &'a str) -> HookFuture<'a, bool>;
}

/// Order hooks registered by providers.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
#[derive(Clone, Default)]
pub struct OrderHooks {
    status: Vec<Arc<dyn OrderStatusHook>>,
    periods: Vec<Arc<dyn LedgerPeriodGuard>>,
}

impl OrderHooks {
    /// Adds a status hook; hooks run in the order added.
    pub fn status_hook(&mut self, hook: Arc<dyn OrderStatusHook>) -> &mut Self {
        self.status.push(hook);
        self
    }

    /// Adds an accounting-period guard; every guard must allow.
    pub fn period_guard(&mut self, guard: Arc<dyn LedgerPeriodGuard>) -> &mut Self {
        self.periods.push(guard);
        self
    }

    /// Keys of the status hooks, in order.
    pub fn status_keys(&self) -> Vec<String> {
        self.status.iter().map(|h| h.key().to_string()).collect()
    }

    /// The status hook with `key`.
    pub fn status_hook_named(&self, key: &str) -> Option<Arc<dyn OrderStatusHook>> {
        self.status.iter().find(|h| h.key() == key).cloned()
    }

    /// Whether every guard allows hand-entered money of `store` on `paid_on`. A guard that fails refuses (closed is
    /// the safe answer for accounting).
    pub async fn period_open(&self, store: &StoreId, paid_on: &str) -> bool {
        for guard in &self.periods {
            match guard.allows(store, paid_on).await {
                Ok(true) => {}
                Ok(false) => return false,
                Err(error) => {
                    tracing::warn!(%error, "an accounting-period guard failed; the entry is refused");
                    return false;
                }
            }
        }
        true
    }
}

/// The order hooks of `config`, created empty on first use; providers add theirs from `ServiceProvider::config`.
///
/// AI-DLC: unit shop-admin · story US-shop-admin-order-side-effects-durable
pub fn order_hooks(config: &mut Config) -> &mut OrderHooks {
    if config.get::<OrderHooks>().is_none() {
        config.set(OrderHooks::default());
    }
    config
        .get_mut::<OrderHooks>()
        .expect("order hooks were inserted just above")
}

/// The order hooks of the running application (none when nothing registered them).
///
/// # Errors
///
/// The container cannot resolve them.
pub async fn registered_order_hooks() -> laravel::Result<OrderHooks> {
    Ok((*laravel::resolve::<OrderHooks>().await?).clone())
}
