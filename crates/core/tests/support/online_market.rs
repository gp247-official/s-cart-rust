//! A fake marketplace behind the framework's HTTP fake, answering like the real API with `platform=rust`: the
//! listing filtered by keyword, free and paid downloads, license checks and the registration of a site. Packages
//! are signed while the test runs with keys the test application takes for the marketplace's own.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005

#![allow(dead_code)]

use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use gp247_core::plugin_manager::application::lifecycle::LifecycleResult;
use gp247_core::plugin_manager::application::online_install::{OnlineIntent, OnlineOutcome, install_online};
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::application::signing::{
    KeyFiles, read_secret_key_file, sign_directory, write_key_pair,
};
use gp247_core::plugin_manager::application::verifier::sha256_hex;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::extensions::scratch_dir;
use laravel::foundation::ApplicationBuilder;
use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::extension_packages::{Package, service, zip_dir};

/// Marketplace API of the tests.
pub const MARKET: &str = "https://market.example/api/v2";
/// Connection license of the test site.
pub const CONNECTION: &str = "site-connection-license";
/// License the fake marketplace accepts.
pub const GOOD_LICENSE: &str = "GOOD-KEY";

/// The key pair called `name`, generated once per test process.
fn key(slot: &'static OnceLock<KeyFiles>, name: &str) -> &'static KeyFiles {
    slot.get_or_init(|| write_key_pair(&scratch_dir("gp247-test-market"), name).expect("generate test key"))
}

/// Key the marketplace signs with.
pub fn main_key() -> &'static KeyFiles {
    static KEY: OnceLock<KeyFiles> = OnceLock::new();
    key(&KEY, "market-main")
}

/// Key the marketplace keeps in reserve.
pub fn reserve_key() -> &'static KeyFiles {
    static KEY: OnceLock<KeyFiles> = OnceLock::new();
    key(&KEY, "market-reserve")
}

/// Key the marketplace no longer signs with.
pub fn retired_key() -> &'static KeyFiles {
    static KEY: OnceLock<KeyFiles> = OnceLock::new();
    key(&KEY, "market-retired")
}

/// A key nobody trusts.
pub fn stranger_key() -> &'static KeyFiles {
    static KEY: OnceLock<KeyFiles> = OnceLock::new();
    key(&KEY, "stranger")
}

/// Test application with a marketplace address and its keys, not connected yet.
pub fn unconnected() -> ApplicationBuilder {
    super::external_services::configure()
        .with_env("GP247_LIBRARY_API", MARKET)
        .with_env("APP_URL", "https://shop.example.com")
        .with_env(
            "GP247_TEST_MARKETPLACE_KEYS",
            format!("{},{}", main_key().public_key, reserve_key().public_key),
        )
        .with_env("GP247_TEST_RETIRED_MARKETPLACE_KEYS", retired_key().key_id.as_str())
}

/// Test application connected to the marketplace.
pub fn connected() -> Application {
    unconnected().with_env("GP247_API_LICENSE", CONNECTION).create()
}

/// One product of the fake marketplace.
#[derive(Clone)]
pub struct Offer {
    /// `Plugins` or `Templates`.
    pub group: String,
    /// The listing item.
    pub item: Value,
    /// Bytes served for it.
    pub zip: Vec<u8>,
}

impl Offer {
    /// `package` signed with `signer`, free of charge.
    pub fn of(package: Package, signer: &KeyFiles) -> Self {
        Self::of_directory(&package.build(), signer)
    }

    /// The package directory `dir`, signed in place with `signer`, free of charge.
    pub fn of_directory(dir: &Path, signer: &KeyFiles) -> Self {
        let manifest: Value =
            serde_json::from_slice(&fs::read(dir.join("gp247.json")).expect("read manifest")).expect("manifest");
        let secret = read_secret_key_file(&signer.secret).expect("read test key");
        sign_directory(dir, &secret).expect("sign package");
        let zip = fs::read(zip_dir(dir)).expect("read zip");
        let key = manifest["configKey"].as_str().expect("key");
        Self {
            group: manifest["configGroup"].as_str().expect("group").to_string(),
            item: json!({
                "name": manifest["name"], "description": format!("What {key} does"), "key": key,
                "sku": format!("sku-{key}"), "version": manifest["version"], "gp247_version": "0.1,1.x",
                "is_free": "1", "price": "0.00", "code": manifest["configCode"], "username": "gp247",
                "platforms": manifest["platforms"], "tier": manifest["tier"], "compatible": true,
                "checksum_sha256": sha256_hex(&zip), "signer_key_id": signer.key_id,
                "link": format!("https://market.example/process/link?key=sku-{key}"),
                "rated": "4.5", "times": "2", "download": "--"
            }),
            zip,
        }
    }

    /// The same product, sold.
    pub fn paid(self) -> Self {
        self.with(|item| {
            item["is_free"] = json!("0");
            item["price"] = json!("49.00");
        })
    }

    /// The same product with its listing changed.
    pub fn with(mut self, change: impl FnOnce(&mut Value)) -> Self {
        change(&mut self.item);
        self
    }

    /// The same product serving other bytes, announced with their checksum when `announced`.
    pub fn serving(mut self, zip: Vec<u8>, announced: bool) -> Self {
        if announced {
            self.item["checksum_sha256"] = json!(sha256_hex(&zip));
        }
        self.zip = zip;
        self
    }
}

/// Value of query parameter `name` of `request`.
pub fn query(request: &Request, name: &str) -> Option<String> {
    Url::parse(request.url())
        .ok()?
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// The listing of `group` for `request`.
fn listing(offers: &[Offer], group: &str, request: &Request) -> FakeResponse {
    let keyword = query(request, "keyword").unwrap_or_default().to_lowercase();
    let items: Vec<&Value> = offers
        .iter()
        .filter(|offer| offer.group == group)
        .map(|offer| &offer.item)
        .filter(|item| {
            ["key", "name"].iter().any(|field| {
                item[*field]
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&keyword)
            })
        })
        .collect();
    let number = |name: &str, default: usize| query(request, name).and_then(|n| n.parse().ok()).unwrap_or(default);
    let (page, size) = (number("page[number]", 1).max(1), number("page[size]", 30).clamp(1, 30));
    let mut counts: std::collections::BTreeMap<String, u64> = std::collections::BTreeMap::new();
    for item in &items {
        *counts
            .entry(item["code"].as_str().unwrap_or_default().to_string())
            .or_default() += 1;
    }
    let shown: Vec<&Value> = items.iter().skip((page - 1) * size).take(size).copied().collect();
    client::response().json(json!({
        "current_page": page, "last_page": items.len().div_ceil(size).max(1), "total": items.len(), "data": shown,
        "meta": { "code_counts": counts }
    }))
}

/// A zip answer.
pub fn zip_response(bytes: Vec<u8>) -> FakeResponse {
    client::response().header("content-type", "application/zip").body(bytes)
}

/// The verdict of the fake marketplace on `license`. As the real one, it can only tell that a license is for another
/// major version when it is told the version.
fn verdict(license: &str, version: Option<&str>) -> (bool, &'static str) {
    match license {
        GOOD_LICENSE => (true, "none"),
        "OLD-KEY" => (false, "expired"),
        "MAJOR-KEY" if version.is_some() => (false, "version"),
        "MAJOR-KEY" => (true, "none"),
        _ => (false, "invalid"),
    }
}

/// A marketplace offering `offers`.
pub fn market(offers: Vec<Offer>) -> HttpFake {
    let (plugins, templates, free, paid) = (offers.clone(), offers.clone(), offers.clone(), offers);
    client::fake()
        .with("market.example/api/v2/plugins*", move |request: &Request| {
            listing(&plugins, "Plugins", request)
        })
        .with("market.example/api/v2/templates*", move |request: &Request| {
            listing(&templates, "Templates", request)
        })
        .with("market.example/process/filev3*", move |request: &Request| {
            let sku = query(request, "key").unwrap_or_default();
            match free
                .iter()
                .find(|o| o.item["sku"] == sku.as_str() && o.item["is_free"] == "1")
            {
                Some(offer) => zip_response(offer.zip.clone()),
                None => {
                    client::response().json(json!({ "error": 1, "msg": "Data not found", "detail": "Product invalid" }))
                }
            }
        })
        .with("market.example/api/v2/extension/download*", move |request: &Request| {
            let (allowed, reason) = verdict(&query(request, "license").unwrap_or_default(), Some("served"));
            if !allowed {
                return client::response().json(
                    json!({ "error": 1, "msg": "License not available", "detail": reason, "expire": "2025-01-01" }),
                );
            }
            let key = query(request, "key").unwrap_or_default();
            match paid.iter().find(|o| o.item["key"] == key.as_str()) {
                Some(offer) => zip_response(offer.zip.clone()),
                None => {
                    client::response().json(json!({ "error": 1, "msg": "Download error", "detail": "Product invalid" }))
                }
            }
        })
        .with("market.example/api/v2/license/validate", |request: &Request| {
            let (allowed, reason) = verdict(
                request.data()["license"].as_str().unwrap_or_default(),
                request.data()["version"].as_str(),
            );
            json!({ "status": "success", "allowed": allowed, "reason": reason, "expire_at": "2027-12-31" })
        })
        .with(
            "market.example/api/v2/register-license",
            client::response().status(201).json(json!({
                "status": "success", "message": "API license registered successfully",
                "data": { "license": "GPLA.a1B2c3D4.20261225080000" }
            })),
        )
        .prevent_stray_requests()
}

/// Installs plugin `key` from the marketplace.
pub async fn install(key: &str) -> LifecycleResult<OnlineOutcome> {
    install_with(key, None, OnlineIntent::Install).await
}

/// Updates plugin `key` from the marketplace.
pub async fn update(key: &str) -> LifecycleResult<OnlineOutcome> {
    install_with(key, None, OnlineIntent::Update).await
}

/// Installs or updates plugin `key`, with a typed license.
pub async fn install_with(key: &str, license: Option<&str>, intent: OnlineIntent) -> LifecycleResult<OnlineOutcome> {
    let service = service().await;
    install_online(&service, (ExtensionGroup::Plugins, key), license, intent, &Actor::cli()).await
}

/// Installs plugin `key` and approves its permissions, so it runs.
pub async fn install_and_approve(key: &str) {
    let outcome = install(key).await.expect("install from the marketplace");
    let OnlineOutcome::Staged(staged) = outcome else {
        panic!("nothing was downloaded: {outcome:?}");
    };
    service()
        .await
        .approve(ExtensionGroup::Plugins, key, &staged.permissions_hash, &Actor::cli())
        .await
        .expect("approve");
}

/// Version of plugin `key` running, if any.
pub async fn running(key: &str) -> Option<String> {
    service()
        .await
        .active()
        .current()
        .await
        .get(ExtensionGroup::Plugins, key)
        .map(|extension| extension.version.as_str().to_string())
}

/// The operator the tests act as.
pub fn operator() -> Actor {
    Actor::cli()
}

/// Text of every event logged on this thread while it lives.
pub struct Logs {
    text: std::sync::Arc<std::sync::Mutex<String>>,
    _guard: tracing::subscriber::DefaultGuard,
}

impl Logs {
    /// What was logged so far.
    pub fn text(&self) -> String {
        self.text.lock().expect("log text").clone()
    }
}

/// Collects what is logged on this thread from now on.
pub fn capture_logs() -> Logs {
    let text = std::sync::Arc::default();
    let guard = tracing::subscriber::set_default(Collector(std::sync::Arc::clone(&text)));
    Logs { text, _guard: guard }
}

/// Appends every field of every event to one text.
struct Collector(std::sync::Arc<std::sync::Mutex<String>>);

impl tracing::Subscriber for Collector {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut line = String::new();
        event.record(&mut FieldText(&mut line));
        let mut text = self.0.lock().expect("log text");
        text.push_str(&line);
        text.push('\n');
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// Writes the fields of an event as `name=value`.
struct FieldText<'a>(&'a mut String);

impl tracing::field::Visit for FieldText<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write as _;
        write!(self.0, "{}={value:?} ", field.name()).expect("write to a string");
    }
}
