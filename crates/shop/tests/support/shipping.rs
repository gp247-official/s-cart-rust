//! Shipping test application: core and shop with test carriers registered the way a plugin crate does. Every carrier
//! is owned by an extension of its own name, so a test turns on exactly the carriers it needs through the snapshot it
//! passes (tests run in parallel and share the process). `FakeFast` can do everything; the others quote only, fail,
//! panic, hang or answer in a currency the shop does not have.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract

use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gp247_core::CoreServiceProvider;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::{ActiveExtension, ActiveSnapshot};
use gp247_core::plugin_manager::application::capabilities::{ProviderOwner, RegisteredProvider, register_provider};
use gp247_core::plugin_manager::domain::manifest::parse;
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use gp247_core::plugin_manager::domain::version::Version;
use gp247_shop::ShopServiceProvider;
use gp247_shop::shipping::{
    CancelsShipments, CreatesShipments, DocumentType, FieldType, HandlesShippingWebhooks, Money, ProviderError,
    ProviderFuture, ProvidesShippingDocuments, RateRequest, RateResult, ShipmentField, ShipmentLookup, ShipmentRef,
    ShipmentRequest, ShipmentResult, ShipmentStatus, ShippingAddress, ShippingCapability, ShippingDocument,
    ShippingItem, ShippingProvider, ShippingRate, TrackingEvent, TracksShipments, WebhookRequest, WebhookResult,
};
use gp247_shop::shop_shipping::application::rate_service::DisplayCurrency;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;

/// A second store.
pub const OTHER_STORE: &str = "STO-01JFAKE0000000000000000002";

/// The carrier that can do everything (two services, COD).
pub const FAST: &str = "FakeFast";
/// A carrier that only quotes, in USD.
pub const FLAT: &str = "FakeFlat";
/// A carrier whose quote fails.
pub const BROKEN: &str = "FakeBroken";
/// A carrier that panics.
pub const PANIC: &str = "FakePanic";
/// A carrier that never answers in time.
pub const SLOW: &str = "FakeSlow";
/// A carrier quoting in a currency the shop does not have.
pub const YEN: &str = "FakeYen";
/// A carrier counting its quotes (for the cache).
pub const COUNTED: &str = "FakeCounted";
/// A carrier answering JSON with a negative price next to valid ones.
pub const NEGATIVE: &str = "FakeNegative";
/// A carrier answering JSON with values an order cannot store next to a valid rate.
pub const UNSTORABLE: &str = "FakeUnstorable";
/// A carrier answering JSON with a free service and the largest values an order stores.
pub const EDGE: &str = "FakeEdge";
/// A carrier answering JSON with 25 rates (`s0`…) and 7 problems with long texts.
pub const MANY: &str = "FakeMany";
/// A carrier answering JSON with service codes and amounts outside the contract next to valid ones.
pub const MALFORMED: &str = "FakeMalformed";
/// A carrier answering JSON with a very long title and impossible delivery times.
pub const WORDY: &str = "FakeWordy";
/// A carrier answering JSON with rates valid forever, for an hour and for an unsaid time.
pub const LASTING: &str = "FakeLasting";

/// A carrier owned by the core that can do everything (the shipment applications only).
pub const CORE_SHIP: &str = "CoreShip";

/// Secret `FakeFast` expects in `x-test-secret` on webhooks.
pub const WEBHOOK_SECRET: &str = "s3cret";

/// Quotes `FakeCounted` answered.
pub static COUNTED_CALLS: AtomicUsize = AtomicUsize::new(0);

/// How a test carrier behaves.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    Works,
    Fails,
    Panics,
    Hangs,
}

/// A configurable in-memory carrier.
struct FakeCarrier {
    key: &'static str,
    behaviour: Behaviour,
    currency: &'static str,
    full: bool,
}

/// One rate.
fn rate(service: &str, amount: &str, currency: &str, eta: Option<(u32, u32)>) -> ShippingRate {
    ShippingRate {
        service_code: service.into(),
        title: format!("Test {service}"),
        amount: Money::parse(amount, currency),
        eta_min_days: eta.map(|e| e.0),
        eta_max_days: eta.map(|e| e.1),
        expires_at: None,
        meta: Default::default(),
    }
}

/// A carrier whose quote is read from JSON, the way the answer of an external service is.
struct JsonCarrier {
    answer: fn() -> serde_json::Value,
}

impl ShippingProvider for JsonCarrier {
    fn rates<'a>(&'a self, _request: &'a RateRequest) -> ProviderFuture<'a, RateResult> {
        Box::pin(async move {
            serde_json::from_value((self.answer)()).map_err(|_| ProviderError::new("service_bad_response", "test"))
        })
    }
}

/// A `shipping_v1` rate in VND as JSON.
fn json_rate(service: &str, amount: &str) -> serde_json::Value {
    serde_json::json!({ "service_code": service, "title": "Json", "amount": { "amount": amount, "currency": "VND" } })
}

/// [`json_rate`] with the fields of `extra` added or replaced.
fn json_rate_with(service: &str, amount: &str, extra: serde_json::Value) -> serde_json::Value {
    let mut rate = json_rate(service, amount);
    if let (Some(rate), serde_json::Value::Object(extra)) = (rate.as_object_mut(), extra) {
        rate.extend(extra);
    }
    rate
}

/// The registration of a [`JsonCarrier`] named `key`.
fn json_registration(key: &str, answer: fn() -> serde_json::Value) -> RegisteredProvider<ShippingCapability> {
    RegisteredProvider {
        id: key.to_string(),
        owner: ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: key.to_string(),
        },
        spec_version: 1,
        order: 0,
        provider: Arc::new(JsonCarrier { answer }),
    }
}

impl ShippingProvider for FakeCarrier {
    fn rates<'a>(&'a self, request: &'a RateRequest) -> ProviderFuture<'a, RateResult> {
        Box::pin(async move {
            match self.behaviour {
                Behaviour::Works => {}
                Behaviour::Fails => return Err(ProviderError::new("refused", "test failure")),
                Behaviour::Panics => panic!("test carrier panics"),
                Behaviour::Hangs => {
                    laravel::task::sleep(laravel::time::ExactDuration::from(std::time::Duration::from_secs(30))).await;
                    return Err(ProviderError::new("late", "too late"));
                }
            }
            if self.key == COUNTED {
                COUNTED_CALLS.fetch_add(1, Ordering::SeqCst);
            }
            if request.destination.province.is_empty() {
                return Ok(RateResult {
                    rates: Vec::new(),
                    errors: vec![gp247_shop::shipping::RateError {
                        code: "address_unsupported".into(),
                        message: String::new(),
                    }],
                });
            }
            // WHY: the price follows the request so tests see "rates for this address and this parcel".
            let kilos = request.total_weight_grams().div_ceil(1000);
            let coded = if request.destination.codes.is_empty() { 0 } else { 1000 };
            let road = 30_000 + 1_000 * kilos + coded;
            let rates = if self.full {
                vec![
                    rate("fly", &(road + 15_000).to_string(), self.currency, Some((1, 2))),
                    rate("road", &road.to_string(), self.currency, Some((2, 4))),
                ]
            } else {
                vec![rate(
                    "",
                    if self.currency == "USD" { "2" } else { "500" },
                    self.currency,
                    None,
                )]
            };
            Ok(RateResult {
                rates,
                errors: Vec::new(),
            })
        })
    }

    fn supports_cod(&self) -> bool {
        self.full
    }

    fn shipments(&self) -> Option<&dyn CreatesShipments> {
        self.full.then_some(self as &dyn CreatesShipments)
    }

    fn cancellation(&self) -> Option<&dyn CancelsShipments> {
        self.full.then_some(self as &dyn CancelsShipments)
    }

    fn documents(&self) -> Option<&dyn ProvidesShippingDocuments> {
        self.full.then_some(self as &dyn ProvidesShippingDocuments)
    }

    fn tracking(&self) -> Option<&dyn TracksShipments> {
        self.full.then_some(self as &dyn TracksShipments)
    }

    fn webhooks(&self) -> Option<&dyn HandlesShippingWebhooks> {
        self.full.then_some(self as &dyn HandlesShippingWebhooks)
    }
}

impl CreatesShipments for FakeCarrier {
    fn create<'a>(&'a self, request: &'a ShipmentRequest) -> ProviderFuture<'a, ShipmentResult> {
        Box::pin(async move {
            if request.note.contains("REFUSE") {
                return Err(ProviderError::new("refused", "address not served"));
            }
            // WHY: a carrier answering with a number it already gave another order.
            let tracking = if request.note.contains("SHARED") {
                "T-SHARED".to_string()
            } else if request.note.contains("ECHO") {
                // What the carrier was told: where to, and each line as pieces × grams of one.
                let lines = request.items.iter().map(|i| format!("{}x{}", i.qty, i.weight_grams));
                format!(
                    "T-{}-{}",
                    request.destination.country,
                    lines.collect::<Vec<_>>().join("-")
                )
            } else {
                format!("T-{}", request.booking_reference)
            };
            // WHY from JSON: a service's answer does not go through `Money::new`.
            let fee = match request.note.as_str() {
                "FEE-NEGATIVE" => "-32000",
                "FEE-HUGE" => "10000000000000",
                _ => "32000",
            };
            let fee = serde_json::from_value(serde_json::json!({ "amount": fee, "currency": "VND" }))
                .map_err(|_| ProviderError::new("bad", "fee"))?;
            Ok(ShipmentResult {
                tracking_number: tracking,
                status: ShipmentStatus::Pending,
                fee: Some(fee),
                tracking_url: "https://track.example.test/T".into(),
                provider_reference: format!("REF-{}", request.booking_reference),
                eta_text: "2 days".into(),
                meta: Default::default(),
            })
        })
    }

    fn form_fields<'a>(&'a self, _store: &'a StoreId) -> ProviderFuture<'a, Vec<ShipmentField>> {
        Box::pin(async {
            Ok(vec![ShipmentField {
                name: "pick_shift".into(),
                label: "Pick-up shift".into(),
                kind: FieldType::Select,
                required: false,
                max: 20,
                options: vec![gp247_shop::shipping::FieldOption {
                    value: "morning".into(),
                    label: "Morning".into(),
                }],
            }])
        })
    }
}

impl CancelsShipments for FakeCarrier {
    fn cancel<'a>(&'a self, shipment: &'a ShipmentRef) -> ProviderFuture<'a, ()> {
        Box::pin(async move {
            if shipment.provider_reference.contains("PICKED") || shipment.tracking_number.contains("PICKED") {
                Err(ProviderError::new("refused", "already picked up"))
            } else {
                Ok(())
            }
        })
    }
}

impl ProvidesShippingDocuments for FakeCarrier {
    fn document<'a>(&'a self, shipment: &'a ShipmentRef, _kind: DocumentType) -> ProviderFuture<'a, ShippingDocument> {
        Box::pin(async move {
            Ok(ShippingDocument {
                content: format!("%PDF-test {}", shipment.tracking_number).into_bytes(),
                mime: "application/pdf".into(),
                filename: "label.pdf".into(),
            })
        })
    }
}

impl TracksShipments for FakeCarrier {
    fn track<'a>(&'a self, shipment: &'a ShipmentRef) -> ProviderFuture<'a, Vec<TrackingEvent>> {
        // WHY: newer than the booking, so the event moves the shipment.
        let at = laravel::now().timestamp().as_second() + 60;
        Box::pin(async move {
            // WHY: a confused carrier also answers about another shipment; only the asked one may move.
            Ok(vec![
                event(
                    &shipment.tracking_number,
                    Some(ShipmentStatus::InTransit),
                    "transporting",
                    at,
                ),
                event("T-ORD-SYNC-OTHER", Some(ShipmentStatus::Returned), "returned", at),
            ])
        })
    }
}

impl HandlesShippingWebhooks for FakeCarrier {
    fn handle<'a>(
        &'a self,
        request: &'a WebhookRequest,
        lookup: &'a dyn ShipmentLookup,
    ) -> ProviderFuture<'a, WebhookResult> {
        Box::pin(async move {
            if request.header("x-test-secret") != Some(WEBHOOK_SECRET) {
                return Ok(WebhookResult::rejected(401));
            }
            let events: Vec<TrackingEvent> =
                serde_json::from_slice(&request.body).map_err(|_| ProviderError::new("bad", "body"))?;
            for e in &events {
                // WHY: a real carrier checks the secret of the store owning the shipment.
                let _ = lookup.store_of(&e.tracking_number).await;
            }
            // WHY: a carrier with one secret per store says which store it verified.
            match request.header("x-test-store") {
                Some(store) => Ok(WebhookResult::accepted_for(store, events)),
                None => Ok(WebhookResult::accepted(events)),
            }
        })
    }
}

/// A tracking event.
pub fn event(tracking: &str, status: Option<ShipmentStatus>, raw: &str, at: i64) -> TrackingEvent {
    TrackingEvent {
        tracking_number: tracking.into(),
        status,
        provider_status: raw.into(),
        occurred_at: at,
        message: String::new(),
        cod_settled: false,
        cod_amount: None,
        fee: None,
    }
}

fn registration(
    key: &'static str,
    behaviour: Behaviour,
    currency: &'static str,
    full: bool,
) -> RegisteredProvider<ShippingCapability> {
    RegisteredProvider {
        id: key.to_string(),
        owner: ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: key.to_string(),
        },
        spec_version: 1,
        order: 0,
        provider: Arc::new(FakeCarrier {
            key,
            behaviour,
            currency,
            full,
        }),
    }
}

/// Registers the test carriers like a plugin crate does.
pub struct TestCarriers;

impl ServiceProvider for TestCarriers {
    fn config(&self, config: &mut Config, _env: &Env) {
        for provider in [
            registration(FAST, Behaviour::Works, "VND", true),
            registration(FLAT, Behaviour::Works, "USD", false),
            registration(BROKEN, Behaviour::Fails, "VND", false),
            registration(PANIC, Behaviour::Panics, "VND", false),
            registration(SLOW, Behaviour::Hangs, "VND", false),
            registration(YEN, Behaviour::Works, "JPY", false),
            registration(COUNTED, Behaviour::Works, "VND", false),
            json_registration(NEGATIVE, || {
                serde_json::json!({ "rates": [
                    json_rate("refund", "-50000"),
                    json_rate("cents", "-0.4"),
                    json_rate("road", "20000"),
                ] })
            }),
            json_registration(UNSTORABLE, || {
                serde_json::json!({ "rates": [
                    json_rate("huge", "10000000000000"),
                    json_rate(&"a".repeat(65), "20000"),
                    json_rate("nul\u{0}", "20000"),
                    json_rate("road", "20000"),
                ] })
            }),
            json_registration(EDGE, || {
                serde_json::json!({ "rates": [
                    json_rate("free", "0"),
                    json_rate(&"a".repeat(64), "9999999999999"),
                ] })
            }),
            json_registration(MANY, || {
                let rates: Vec<_> = (0..25)
                    .map(|i| json_rate(&format!("s{i}"), &(20_000 + i).to_string()))
                    .collect();
                let problem = serde_json::json!({ "code": "area_unsupported", "message": "đ".repeat(300) });
                serde_json::json!({ "rates": rates, "errors": vec![problem; 7] })
            }),
            json_registration(MALFORMED, || {
                serde_json::json!({ "rates": [
                    json_rate("two words", "20000"),
                    json_rate("đường", "20000"),
                    json_rate("a:b", "20000"),
                    json_rate("precise", "1.00001"),
                    json_rate("Road_2-day", "20000.0000"),
                    json_rate("", "21000"),
                ] })
            }),
            json_registration(WORDY, || {
                serde_json::json!({ "rates": [
                    json_rate_with("long", "20000", serde_json::json!({ "title": "đ".repeat(300) })),
                    json_rate_with("late", "21000", serde_json::json!({ "eta_min_days": 1, "eta_max_days": 366 })),
                    json_rate_with("reversed", "22000", serde_json::json!({ "eta_min_days": 5, "eta_max_days": 2 })),
                    json_rate_with("year", "23000", serde_json::json!({ "eta_min_days": 2, "eta_max_days": 365 })),
                ] })
            }),
            json_registration(LASTING, || {
                let hour = laravel::now().timestamp().as_second() + 3600;
                serde_json::json!({ "rates": [
                    json_rate_with("forever", "20000", serde_json::json!({ "expires_at": i64::MAX })),
                    json_rate_with("hour", "21000", serde_json::json!({ "expires_at": hour })),
                    json_rate("unsaid", "22000"),
                ] })
            }),
        ] {
            register_provider(config, provider).expect("test carrier registers");
        }
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// Registers [`CORE_SHIP`], always on.
pub struct CoreCarrier;

impl ServiceProvider for CoreCarrier {
    fn config(&self, config: &mut Config, _env: &Env) {
        let mut registration = registration(CORE_SHIP, Behaviour::Works, "VND", true);
        registration.owner = ProviderOwner::Core;
        register_provider(config, registration).expect("core carrier registers");
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The shipment test application: [`CORE_SHIP`] runs for every store.
pub fn shipments_configure() -> ApplicationBuilder {
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(TestCarriers);
            providers.add(CoreCarrier);
            providers.add(super::address::TestAddressProviders);
            providers.add(ShopServiceProvider);
        })
        .with_views(|views, _| {
            views.namespace("gp247_test", "tests/views");
        })
        .with_auth(|auth, config| {
            gp247_core::admin_shell::admin_auth(auth, config);
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(laravel::inertia::middleware(super::admin::TestInertia));
            });
        });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// Creates the shipment test application.
pub fn shipments_create() -> Application {
    shipments_configure().create()
}

/// Inserts an order of the root store (`balance` owed, VND, paid by `payment_method`, order `status`) with one line
/// of a product that no longer exists; returns its id.
pub async fn order(id: &str, payment_method: &str, balance: &str, status: i32) -> String {
    let balance = Decimal::from_str(balance).expect("balance");
    db::query!(
        "INSERT INTO gp247_shop_order (id, customer_id, currency, exchange_rate, first_name, last_name, phone, email, country, city, ward, address1, subtotal, total, balance, received, payment_method, shipping_method, status, shipping_status, store_id, created_at)
         VALUES ({id}, '0', 'VND', 1, 'Nguyễn', 'Văn B', '0912345678', 'b@example.test', 'VN', 'Hà Nội', 'Phường Ba Đình', '1 Hoàng Diệu', 300000, 300000, {balance}, 0, {payment_method}, 'CoreShip', {status}, 1, '1', LOCALTIMESTAMP(0))"
    )
    .insert()
    .await
    .expect("insert order");
    let line = format!("{id}-L1");
    db::query!(
        "INSERT INTO gp247_shop_order_detail (id, order_id, product_id, name, price, qty, total_price, sku, attribute, store_id, currency, exchange_rate) VALUES ({line}, {id}, 'PRD-GONE', 'Áo thun', 150000, 2, 300000, 'AT-01', '', '1', 'VND', 1)"
    )
    .insert()
    .await
    .expect("insert order line");
    id.to_string()
}

/// `shipping_status` of order `id`.
pub async fn shipping_status(id: &str) -> i32 {
    db::query!("SELECT shipping_status FROM gp247_shop_order WHERE id = {id}")
        .scalar::<i32>()
        .await
        .expect("order")
        .expect("status")
}

/// History lines of order `id`, oldest first.
pub async fn history(id: &str) -> Vec<String> {
    db::query!("SELECT content FROM gp247_shop_order_history WHERE order_id = {id} ORDER BY add_date, id")
        .select_as()
        .await
        .expect("history")
}

/// Events stored for shipment `id`.
pub async fn event_count(id: &str) -> i64 {
    db::query!("SELECT COUNT(*) FROM gp247_shop_shipment_event WHERE shipment_id = {id}")
        .scalar::<i64>()
        .await
        .expect("count")
        .unwrap_or(0)
}

/// The shipping test application.
pub fn configure() -> ApplicationBuilder {
    let builder = Application::configure().with_providers(|providers| {
        providers.add(CoreServiceProvider);
        providers.add(TestCarriers);
        providers.add(ShopServiceProvider);
    });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// Creates the shipping test application.
pub fn create() -> Application {
    configure().create()
}

/// The admin test application with the test carriers.
pub fn admin_configure() -> ApplicationBuilder {
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(TestCarriers);
            providers.add(ShopServiceProvider);
        })
        .with_views(|views, _| {
            views.namespace("gp247_test", "tests/views");
        })
        .with_auth(|auth, config| {
            gp247_core::admin_shell::admin_auth(auth, config);
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(laravel::inertia::middleware(super::admin::TestInertia));
            });
        });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// Creates the admin test application with the test carriers.
pub fn admin_create() -> Application {
    admin_configure().create()
}

/// A running bundled extension `key` (off for `off_store` when given).
pub fn extension(key: &str, off_store: Option<&str>) -> ActiveExtension {
    let json = format!(
        r#"{{"manifestVersion":1,"configGroup":"Plugins","configKey":"{key}","configCode":"Shipping","version":"1.0.0","tier":"bundled","platforms":["rust"],"storeScope":"store","capabilities":[{{"name":"shipping","version":1}}]}}"#
    );
    ActiveExtension {
        group: ExtensionGroup::Plugins,
        key: key.into(),
        tier: Tier::Bundled,
        version: Version::parse("1.0.0").expect("version"),
        path: std::path::PathBuf::new(),
        manifest: Arc::new(parse(json.as_bytes()).expect("test manifest").manifest),
        enabled_globally: true,
        store_flags: off_store
            .map(|s| BTreeMap::from([(s.to_string(), false)]))
            .unwrap_or_default(),
    }
}

/// A snapshot where exactly `keys` run.
pub fn snapshot(keys: &[&str]) -> Arc<ActiveSnapshot> {
    Arc::new(ActiveSnapshot::new(keys.iter().map(|k| extension(k, None)).collect()))
}

/// Stores `value` for `key` on `store` (`"0"` = GLOBAL) and drops the cached configuration.
pub async fn set_config(store: &str, key: &str, value: &str) {
    super::address::set_config(store, key, value).await;
}

/// Shop currencies: VND base (rate 1), USD (0.00004).
pub async fn currencies() {
    for (code, rate, precision, base) in [("VND", "1", 0_i16, 1_i16), ("USD", "0.00004", 2, 0)] {
        let rate = Decimal::from_str(rate).expect("rate");
        db::query!(
            "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, status, is_base, sort)
             SELECT {code}, {code}, {code}, {rate}, {precision}, 1, {base}, 0
             WHERE NOT EXISTS (SELECT 1 FROM gp247_shop_currency WHERE code = {code}::text)"
        )
        .insert()
        .await
        .expect("insert currency");
    }
}

/// Shipping on with a complete pick-up address on GLOBAL.
pub async fn shipping_on() {
    currencies().await;
    for (key, value) in [
        ("use_shipping", "1"),
        ("shipping_origin_name", "Shop A"),
        ("shipping_origin_phone", "0901234567"),
        ("shipping_origin_province", "TP. Hồ Chí Minh"),
        ("shipping_origin_address", "12 Lê Lợi"),
    ] {
        set_config("0", key, value).await;
    }
}

/// The display currency VND.
pub fn vnd() -> DisplayCurrency {
    DisplayCurrency {
        code: "VND".into(),
        rate: Decimal::from(1),
        precision: 0,
    }
}

/// A destination in Hà Nội.
pub fn hanoi() -> ShippingAddress {
    ShippingAddress {
        name: "Nguyễn Văn B".into(),
        phone: "0912345678".into(),
        country: "VN".into(),
        province: "Hà Nội".into(),
        ward: "Phường Ba Đình".into(),
        line1: "1 Hoàng Diệu".into(),
        ..ShippingAddress::default()
    }
}

/// One line of goods weighing `grams` per unit.
pub fn goods(grams: u32, qty: u32) -> ShippingItem {
    ShippingItem {
        name: "Áo thun".into(),
        qty,
        weight_grams: grams,
        unit_value: Money::parse("150000", "VND"),
        sku: "AT-01".into(),
        length_cm: 0,
        width_cm: 0,
        height_cm: 0,
        product_id: "P1".into(),
        variant: String::new(),
        barcode: String::new(),
        mpn: String::new(),
        brand: String::new(),
        category: String::new(),
        image_url: String::new(),
        meta: Default::default(),
    }
}

/// A request from the root store to `destination` for `items`.
pub fn request(destination: ShippingAddress, items: Vec<ShippingItem>) -> RateRequest {
    RateRequest {
        store_id: StoreId::root().as_str().to_string(),
        origin: ShippingAddress::default(),
        destination,
        items,
        declared_value: Money::parse("300000", "VND"),
        cod_amount: None,
        payment_method: String::new(),
    }
}
