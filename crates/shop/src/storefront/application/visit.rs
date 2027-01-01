//! What a cart and a checkout are kept in between two requests. The pages of the site keep them in the session; the REST API,
//! which has none, keeps them in the database under their owner. The rules of the cart and the checkout know only this.
// @aidlc-unit storefront
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-story US-api-commerce-web-parity
// @aidlc-adr ADR-storefront-session-cart

use laravel::prelude::Session;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Values of one shopper by key.
///
/// AI-DLC: unit storefront · story US-api-commerce-web-parity
pub trait Visit: Send + Sync {
    /// The value kept under `key`.
    fn value(&self, key: &str) -> Option<Value>;

    /// Keeps `value` under `key`.
    fn keep(&self, key: &str, value: Value);
}

impl Visit for Session {
    fn value(&self, key: &str) -> Option<Value> {
        self.get(key)
    }

    fn keep(&self, key: &str, value: Value) {
        self.put(key, value);
    }
}

impl dyn Visit + '_ {
    /// The value kept under `key`, when it is a `T`.
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        serde_json::from_value(self.value(key)?).ok()
    }

    /// Keeps `value` under `key`.
    pub fn put(&self, key: &str, value: impl Serialize) {
        match serde_json::to_value(value) {
            Ok(value) => self.keep(key, value),
            Err(error) => laravel::report(laravel::Error::from(error)),
        }
    }
}
