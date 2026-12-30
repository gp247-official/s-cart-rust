//! Events of the extension lifecycle: `ExtensionChanging` is a pre-change signal (a backup listens to it; a
//! failing listener never blocks the change), `ExtensionChanged` follows the commit.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-pre-change-hook
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

use laravel::event::Event;

/// The running version of an extension is about to change.
///
/// AI-DLC: unit plugin-manager · story US-PLG-pre-change-hook
#[derive(Debug, Clone, PartialEq, Eq, Event)]
pub struct ExtensionChanging {
    /// `Plugins` or `Templates`.
    pub group: String,
    /// Extension key.
    pub key: String,
    /// Lifecycle action (`approve`, `rollback`, `uninstall`, …).
    pub action: String,
    /// Version running before the change.
    pub from_version: Option<String>,
    /// Version running after the change (`None` when removed).
    pub to_version: Option<String>,
}

/// The running version (or the enabled state) of an extension changed and was committed.
///
/// AI-DLC: unit plugin-manager · story US-PLG-pre-change-hook
#[derive(Debug, Clone, PartialEq, Eq, Event)]
pub struct ExtensionChanged {
    /// `Plugins` or `Templates`.
    pub group: String,
    /// Extension key.
    pub key: String,
    /// Lifecycle action.
    pub action: String,
    /// Version running before the change.
    pub from_version: Option<String>,
    /// Version running now.
    pub to_version: Option<String>,
}

/// Dispatches `ExtensionChanging`; a failing listener is reported, never returned.
///
/// AI-DLC: unit plugin-manager · story US-PLG-pre-change-hook
pub async fn announce_changing(event: ExtensionChanging) {
    if let Err(error) = event.dispatch().await {
        tracing::warn!(%error, "an ExtensionChanging listener failed; the change goes on");
    }
}

/// Dispatches `ExtensionChanged`; a failing listener is reported, never returned (the change is committed).
///
/// AI-DLC: unit plugin-manager · story US-PLG-pre-change-hook
pub async fn announce_changed(event: ExtensionChanged) {
    if let Err(error) = event.dispatch().await {
        tracing::warn!(%error, "an ExtensionChanged listener failed");
    }
}

/// An external service (P2) called the core back with a verified, fresh, never-seen message about one of its
/// approved capabilities. Listeners (shipping tracking, payment confirmation…) must be idempotent on `nonce`
/// (ADR-plugin-manager-inbound-service-webhook).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq, Event)]
pub struct ServiceWebhookReceived {
    /// Service key.
    pub key: String,
    /// Capability the message is about.
    pub capability: String,
    /// Event name chosen by the capability's specification.
    pub event: String,
    /// `data` of the message, as JSON text.
    pub payload: String,
    /// Nonce of the message (idempotency key).
    pub nonce: String,
}
