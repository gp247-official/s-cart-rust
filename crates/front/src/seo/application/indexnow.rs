//! IndexNow of a store (PHP `IndexNow`): the key the owner switches on, the key file, and the request telling the
//! search engines which addresses changed — sent from a queued job, to one fixed host, never slowing a save.
// @aidlc-unit seo
// @aidlc-story US-SEO-indexnow
// @aidlc-adr ADR-seo-url-lifecycle-events

use gp247_core::kernel::StoreId;
use laravel::http::client::Client;
use laravel::prelude::*;

use super::config::{keys, settings};
use super::settings::save;
use super::urls::store_base_url;
use crate::seo::domain::indexnow::{ENDPOINT, TIMEOUT_SECONDS, is_key, payload};

/// Configuration code of the IndexNow settings.
const CONFIG_CODE: &str = "seo_meta_settings";

/// The store's key when valid, else empty.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub async fn key(store: &StoreId) -> String {
    let key = settings(store).await.text(keys::INDEXNOW_KEY);
    if is_key(&key) { key } else { String::new() }
}

/// Whether the store announces changes (switched on and holding a key).
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub async fn enabled(store: &StoreId) -> bool {
    let settings = settings(store).await;
    settings.on_when_one(keys::INDEXNOW_ENABLED) && is_key(&settings.text(keys::INDEXNOW_KEY))
}

/// A new key: 32 lower-case hex characters from the system's secure random source.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub fn generate_key() -> String {
    // WHY: the framework's random string comes from the operating system's secure source; each character is folded
    // onto one hex digit (the key is public, uniformity matters little).
    laravel::str::random(32)
        .bytes()
        .map(|byte| char::from_digit(u32::from(byte % 16), 16).unwrap_or('0'))
        .collect()
}

/// Switches IndexNow on or off; switching on gives the store a key when it has none (or `regenerate`).
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub async fn configure(store: &StoreId, on: bool, regenerate: bool) -> laravel::Result<String> {
    let mut current = key(store).await;
    let mut pairs = vec![(
        keys::INDEXNOW_ENABLED.to_string(),
        if on { "1" } else { "0" }.to_string(),
    )];
    if regenerate || (on && current.is_empty()) {
        current = generate_key();
        pairs.push((keys::INDEXNOW_KEY.to_string(), current.clone()));
    }
    save(store, CONFIG_CODE, &pairs).await?;
    Ok(current)
}

/// Sends `urls` of `store` to IndexNow in one request; a refusal or network failure is logged, never raised.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub async fn submit(store: &StoreId, urls: &[String]) {
    if urls.is_empty() || !enabled(store).await {
        return;
    }
    let Ok(base) = store_base_url(store).await else {
        return;
    };
    let Some(body) = payload(&base, &key(store).await, urls) else {
        return;
    };
    // WHY: the host is a constant of the code and redirects are not followed, so a store setting can never point
    // this request elsewhere (NFR-SEC-external-service-calls).
    let outcome = Client::new()
        .configure_transport(|transport| transport.redirect(laravel::http::client::reqwest::redirect::Policy::none()))
        .timeout(TIMEOUT_SECONDS.seconds())
        .post(ENDPOINT)
        .accept_json()
        .json(body)
        .await;
    match outcome {
        Ok(response) if response.successful() => {}
        Ok(response) => {
            tracing::warn!(store = store.as_str(), status = %response.status(), "IndexNow refused the request");
        }
        Err(error) => tracing::warn!(store = store.as_str(), %error, "IndexNow could not be reached"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_keys_have_the_indexnow_shape() {
        let key = generate_key();
        assert!(is_key(&key), "{key}");
        assert_ne!(key, generate_key());
    }
}
