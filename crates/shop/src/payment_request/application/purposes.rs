//! The purposes registered at boot (S-Cart PHP `PurposeRegistry`): built-in `free`, others from packages and plugins,
//! each available for a store only while its owner runs there.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-purpose-registry
// @aidlc-story US-payment-request-owner-validation
// @aidlc-adr ADR-payment-request-purpose-registry

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use gp247_core::kernel::StoreId;
use gp247_core::plugin_manager::application::active::ActiveSnapshot;
use gp247_core::plugin_manager::application::capabilities::ProviderOwner;
use serde::Serialize;

use super::guard::{Panicked, guarded};
use crate::payment_request::contract::{PaymentFuture, PaymentPurpose, RegisteredPurpose, SubjectSpec};
use crate::payment_request::domain::model::{Direction, PaymentMovement, PaymentRequest};
use crate::payment_request::domain::movement::PurposeState;
use crate::payment_request::domain::rules::PurposeTerms;

/// Key of the built-in purpose.
pub const FREE: &str = "free";

/// "Free collection / payment": the request itself is the voucher, nobody else keeps a ledger.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
#[derive(Debug, Clone, Copy, Default)]
pub struct FreePurpose;

impl PaymentPurpose for FreePurpose {
    fn key(&self) -> &str {
        FREE
    }

    fn label_key(&self) -> &str {
        "admin.payment_request.purpose_free"
    }

    fn directions(&self) -> &[Direction] {
        &[Direction::In, Direction::Out]
    }

    fn on_settled<'a>(
        &'a self,
        _: &'a PaymentRequest,
        _: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn on_reversed<'a>(
        &'a self,
        _: &'a PaymentRequest,
        _: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

/// A purpose offered by the form.
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurposeOption {
    /// Key.
    pub value: String,
    /// Translation key of its name.
    pub label_key: String,
    /// Allowed directions.
    pub directions: Vec<Direction>,
    /// Subject field it asks for.
    pub subject: Option<SubjectSpec>,
    /// Whether an administrator may create such a request.
    #[serde(skip)]
    pub by_hand: bool,
}

/// The purposes of the application, locked at boot.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
pub struct PurposeRegistry {
    purposes: Vec<RegisteredPurpose>,
    reported: Mutex<BTreeSet<String>>,
}

impl PurposeRegistry {
    /// The registry of `declared` purposes.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub fn new(declared: Vec<RegisteredPurpose>) -> Self {
        Self {
            purposes: declared,
            reported: Mutex::new(BTreeSet::new()),
        }
    }

    /// Purpose `key`, when registered.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub fn get(&self, key: &str) -> Option<&RegisteredPurpose> {
        self.purposes.iter().find(|p| p.purpose.key() == key)
    }

    /// Whether the owner of `key` runs for `store` and says it is ready.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub async fn available(&self, key: &str, store: &StoreId, snapshot: &ActiveSnapshot) -> bool {
        let Some(registered) = self.get(key) else {
            self.report(key, "not registered");
            return false;
        };
        let running = match &registered.owner {
            ProviderOwner::Core => true,
            ProviderOwner::Extension { group, key: owner } => snapshot.is_enabled(*group, owner, store),
        };
        if !running {
            return false;
        }
        match guarded(registered.purpose.available()).await {
            Ok(ready) => ready,
            Err(Panicked) => {
                self.report(key, "availability check panicked");
                false
            }
        }
    }

    /// Whether `request` may be paid through a gateway now: its owner runs for `store` and still wants the money. An owner
    /// that fails to answer stops the payment — money it could not place would be worse.
    ///
    /// AI-DLC: unit payment-request · story US-LW-web-order-unpaid-gateway
    pub async fn payable(&self, request: &PaymentRequest, store: &StoreId, snapshot: &ActiveSnapshot) -> bool {
        if !self.available(&request.purpose, store, snapshot).await {
            return false;
        }
        let Some(registered) = self.get(&request.purpose) else {
            return false;
        };
        match guarded(registered.purpose.still_payable(request)).await {
            Ok(payable) => payable,
            Err(Panicked) => {
                self.report(&request.purpose, "payable check panicked");
                false
            }
        }
    }

    /// What `key` allows for `store` (`None` when not registered).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub async fn terms(&self, key: &str, store: &StoreId, snapshot: &ActiveSnapshot) -> Option<PurposeTerms> {
        let registered = self.get(key)?;
        let available = self.available(key, store, snapshot).await;
        Some(PurposeTerms {
            directions: registered.purpose.directions().to_vec(),
            subject_types: registered
                .purpose
                .subject()
                .map(|spec| spec.types.into_iter().map(|(kind, _)| kind).collect())
                .unwrap_or_default(),
            available,
        })
    }

    /// Recording state of `key` for `store`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub async fn state(&self, key: &str, store: &StoreId, snapshot: &ActiveSnapshot) -> PurposeState {
        PurposeState {
            settleable: self.available(key, store, snapshot).await,
            allow_over: self.get(key).is_some_and(|p| p.purpose.allow_over()),
        }
    }

    /// Purposes the form offers for `store`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub async fn options(&self, store: &StoreId, snapshot: &ActiveSnapshot) -> Vec<PurposeOption> {
        let mut options = Vec::new();
        for registered in &self.purposes {
            let key = registered.purpose.key();
            if self.available(key, store, snapshot).await {
                options.push(PurposeOption {
                    value: key.to_string(),
                    label_key: registered.purpose.label_key().to_string(),
                    directions: registered.purpose.directions().to_vec(),
                    subject: registered.purpose.subject(),
                    by_hand: registered.purpose.offered_by_hand(),
                });
            }
        }
        options
    }

    /// Whether an administrator may choose purpose `key` (one that is not registered is refused by its own rule).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub fn by_hand(&self, key: &str) -> bool {
        self.get(key)
            .is_none_or(|registered| registered.purpose.offered_by_hand())
    }

    /// Translation key of the name of `key` (the key itself when not registered).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub fn label_key(&self, key: &str) -> String {
        self.get(key)
            .map_or_else(|| key.to_string(), |p| p.purpose.label_key().to_string())
    }

    /// The purpose object of `key`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub fn purpose(&self, key: &str) -> Option<Arc<dyn PaymentPurpose>> {
        self.get(key).map(|p| Arc::clone(&p.purpose))
    }

    /// Logs once per process that purpose `key` cannot take money.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
    pub fn report(&self, key: &str, why: &str) {
        let first = self
            .reported
            .lock()
            .map(|mut seen| seen.insert(key.to_string()))
            // WHY: a poisoned set must not silence the warning.
            .unwrap_or(true);
        if first {
            let key: String = key.chars().filter(|c| !c.is_control()).take(64).collect();
            tracing::warn!(purpose = %key, why, "payment purpose unavailable: requests stay readable, no money can be recorded by hand");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_purpose_allows_both_directions_and_asks_no_subject() {
        let free = FreePurpose;
        assert_eq!(free.key(), FREE);
        assert_eq!(free.directions(), &[Direction::In, Direction::Out]);
        assert!(free.subject().is_none());
        assert!(!free.allow_over());
        let registry = PurposeRegistry::new(vec![RegisteredPurpose {
            owner: ProviderOwner::Core,
            purpose: Arc::new(FreePurpose),
        }]);
        assert!(registry.get(FREE).is_some());
        assert_eq!(registry.label_key("gone"), "gone");
        assert_eq!(registry.label_key(FREE), "admin.payment_request.purpose_free");
    }
}
