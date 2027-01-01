//! Two kinds of events of a made-up crate, each on a screen of its own, and what the log holds.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-record

#![allow(dead_code)]

use std::sync::LazyLock;

use gp247_core::admin_shell::admin_slots;
use gp247_core::admin_shell::domain::route_rule::RouteRule;
use gp247_core::api_sync::application::events::{EVENT_LOG, NewEvent, event_types, record};
use gp247_core::api_sync::domain::event_type::EventType;
use gp247_core::compat_foundation::application::api::switches::turn;
use laravel::config::{Config, Env};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use serde_json::json;

/// Kind on the `parcels` screen.
pub const SENT: &str = "parcel.sent";
/// Kind on the `shelves` screen.
pub const MOVED: &str = "shelf.moved";

/// The crate.
struct Depot;

impl ServiceProvider for Depot {
    fn config(&self, config: &mut Config, _env: &Env) {
        admin_slots(config)
            .route(RouteRule::new("parcels"))
            .route(RouteRule::new("shelves"));
        event_types(config)
            .add(EventType {
                name: SENT,
                fields: &["weight"],
                screen: "parcels",
            })
            .add(EventType {
                name: MOVED,
                fields: &["to"],
                screen: "shelves",
            });
    }
}

/// The core with the crate and a key for its secrets.
pub fn create() -> Application {
    static KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));
    crate::support::configure()
        .with_env("GP247_SECRET_KEY", KEY.as_str())
        .with_providers(|providers| {
            providers.add(Depot);
        })
        .create()
}

/// Turns the log on.
pub async fn log_on() {
    assert!(turn(EVENT_LOG.key, true).await.expect("save the switch"));
}

/// Records one event of `kind` about `subject` and returns its id.
pub async fn happen(kind: &'static str, subject: &str) -> i64 {
    record(vec![NewEvent {
        kind,
        subject: subject.to_owned(),
        store: Some("1".to_owned()),
        data: json!({ "weight": 3, "email": "ann@example.test" }),
    }])
    .await;
    last_id().await
}

/// Id of the newest event, `0` in an empty log.
pub async fn last_id() -> i64 {
    db::query!("SELECT COALESCE(MAX(id), 0) FROM gp247_api_event")
        .scalar::<i64>()
        .await
        .expect("read the log")
        .expect("a number")
}
