//! Payment request test application: core and shop with test purposes and gateways registered the way a plugin crate
//! does — an owner keeping its own ledger table, an owner that refuses, one that checks requests and lists refund
//! sources, one owned by an extension, and a gateway that collects and refunds (failing on demand).
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-purpose-registry
// @aidlc-story US-payment-request-gateway-capability

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use gp247_core::CoreServiceProvider;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::{ActiveExtension, ActiveSnapshot, ServiceEndpoint};
use gp247_core::plugin_manager::application::capabilities::{ProviderOwner, RegisteredProvider, register_provider};
use gp247_core::plugin_manager::domain::manifest::parse;
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use gp247_core::plugin_manager::domain::version::Version;
use gp247_core::testing::extensions::scratch_dir;
use gp247_front::FrontServiceProvider;
use gp247_shop::ShopServiceProvider;
use gp247_shop::payment::{
    CollectInput, CollectResult, Collects, Direction, GatewayError, PaymentCapability, PaymentFuture, PaymentGateway,
    PaymentMovement, PaymentPurpose, PaymentRequest, RefundInput, RefundResult, RefundSource, Refunds, Rejected,
    RequestToCheck, SubjectSpec, register_purpose,
};
use gp247_shop::payment_request::application::records::{RequestRow, find_request};
use gp247_shop::payment_request::application::service::{PaymentContext, create};
use gp247_shop::payment_request::domain::rules::RequestDraft;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;

/// Purpose whose owner keeps the table `test_owner_ledger`.
pub const LEDGER: &str = "test.ledger";
/// Purpose whose owner refuses every movement.
pub const REFUSING: &str = "test.refusing";
/// Purpose naming order subjects, checking requests and listing refund sources.
pub const ORDERS: &str = "test.orders";
/// Purpose owned by the extension [`PLUGIN_KEY`].
pub const PLUGIN_PURPOSE: &str = "test.plugin";
/// Key of the test extension.
pub const PLUGIN_KEY: &str = "FakePlugin";
/// Gateway that collects and refunds.
pub const FAKE_PAY: &str = "FakePay";
/// Gateway that only collects.
pub const COLLECT_ONLY: &str = "CollectOnly";
/// Key of the test external payment service.
pub const SERVICE_KEY: &str = "PayService";
/// Subject id prefix making [`FAKE_PAY`] refuse.
pub const FAIL: &str = "fail";
/// Subject id whose owner ledger needs table `test_owner_online`: until a test creates it, settling fails with a
/// database error, as when the database drops a connection or breaks a deadlock.
pub const DATABASE_DOWN: &str = "database-down";

/// Gateway calls by subject id (tests mark their requests with a unique subject id).
static CALLS: Mutex<Vec<(String, &'static str)>> = Mutex::new(Vec::new());

/// Number of calls of `operation` made for requests marked `marker`.
pub fn calls(marker: &str, operation: &str) -> usize {
    CALLS
        .lock()
        .map(|c| c.iter().filter(|(m, op)| m == marker && *op == operation).count())
        .unwrap_or(0)
}

fn record_call(request: &PaymentRequest, operation: &'static str) -> String {
    let marker = request.subject_id.clone().unwrap_or_default();
    if let Ok(mut calls) = CALLS.lock() {
        calls.push((marker.clone(), operation));
    }
    marker
}

/// Writes owner-ledger rows (idempotent on the movement id).
async fn owner_write(movement: &PaymentMovement, kind: &str) -> laravel::Result<()> {
    db::query!("CREATE TABLE IF NOT EXISTS test_owner_ledger (movement_id bigint PRIMARY KEY, kind text NOT NULL)")
        .insert()
        .await?;
    let id = movement.id;
    db::query!("INSERT INTO test_owner_ledger (movement_id, kind) VALUES ({id}, {kind}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;
    Ok(())
}

/// Rows of the owner's ledger (none when the table was never created).
pub async fn owner_rows() -> Vec<(i64, String)> {
    #[derive(db::FromRow)]
    struct Row {
        movement_id: i64,
        kind: String,
    }
    let exists = db::query!("SELECT to_regclass('test_owner_ledger')::text")
        .scalar::<String>()
        .await
        .ok()
        .flatten();
    if exists.is_none() {
        return Vec::new();
    }
    db::query!("SELECT movement_id, kind FROM test_owner_ledger ORDER BY movement_id")
        .select_as::<Row>()
        .await
        .expect("owner ledger")
        .into_iter()
        .map(|r| (r.movement_id, r.kind))
        .collect()
}

/// A test purpose.
struct TestPurpose {
    key: &'static str,
    refuse: bool,
    orders: bool,
}

impl PaymentPurpose for TestPurpose {
    fn key(&self) -> &str {
        self.key
    }

    fn label_key(&self) -> &str {
        self.key
    }

    fn directions(&self) -> &[Direction] {
        &[Direction::In, Direction::Out]
    }

    fn subject(&self) -> Option<SubjectSpec> {
        self.orders.then(|| SubjectSpec {
            types: vec![("shop_order".into(), "test.order".into())],
            label_key: "test.order_id".into(),
            help_key: None,
        })
    }

    fn validate_request<'a>(&'a self, request: &'a RequestToCheck) -> PaymentFuture<'a, Result<(), Rejected>> {
        Box::pin(async move {
            if !self.orders {
                return Ok(());
            }
            if request.subject_id.as_deref() == Some("missing") {
                return Err(Rejected {
                    field: Some("subject_id"),
                    message: "Order not found".into(),
                });
            }
            if request.amount > Decimal::from(1000) {
                return Err(Rejected {
                    field: None,
                    message: "More than the order balance".into(),
                });
            }
            Ok(())
        })
    }

    fn refund_sources<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, Vec<RefundSource>> {
        Box::pin(async move {
            if !self.orders {
                return Vec::new();
            }
            let marker = request.subject_id.clone().unwrap_or_default();
            vec![
                RefundSource {
                    gateway: FAKE_PAY.into(),
                    gateway_ref: format!("pi_{marker}"),
                    refundable: Decimal::from(50),
                    label: "Checkout payment".into(),
                },
                RefundSource {
                    gateway: "manual".into(),
                    gateway_ref: "cash".into(),
                    refundable: Decimal::from(50),
                    label: "Cash".into(),
                },
                RefundSource {
                    gateway: COLLECT_ONLY.into(),
                    gateway_ref: "co_1".into(),
                    refundable: Decimal::from(50),
                    label: "Cannot refund".into(),
                },
            ]
        })
    }

    fn on_settled<'a>(
        &'a self,
        request: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(async move {
            owner_write(movement, "settled").await?;
            if request.subject_id.as_deref() == Some(DATABASE_DOWN) {
                db::query!("SELECT COUNT(*) FROM test_owner_online")
                    .scalar::<i64>()
                    .await?;
            }
            if self.refuse {
                return Err(laravel::Error::msg("the owner refuses"));
            }
            Ok(())
        })
    }

    fn on_reversed<'a>(
        &'a self,
        _: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>> {
        Box::pin(async move { owner_write(movement, "reversed").await })
    }
}

/// A test gateway.
struct FakeGateway {
    key: &'static str,
    refunds: bool,
}

impl PaymentGateway for FakeGateway {
    fn key(&self) -> &str {
        self.key
    }

    fn label_key(&self) -> &str {
        self.key
    }

    fn available_for<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, bool> {
        Box::pin(async move { request.subject_id.as_deref() != Some("unavailable") })
    }

    fn collector(&self) -> Option<&dyn Collects> {
        Some(self)
    }

    fn refunder(&self) -> Option<&dyn Refunds> {
        self.refunds.then_some(self as &dyn Refunds)
    }
}

impl Collects for FakeGateway {
    fn collect<'a>(
        &'a self,
        request: &'a PaymentRequest,
        input: &'a CollectInput,
    ) -> PaymentFuture<'a, Result<CollectResult, GatewayError>> {
        Box::pin(async move {
            let marker = record_call(request, "collect");
            if marker.starts_with(FAIL) {
                return Err(GatewayError::Refused("declined".into()));
            }
            Ok(CollectResult {
                redirect_url: format!("https://pay.example/session/{}?amount={}", request.id, input.amount),
                session_ref: format!("cs_{marker}"),
            })
        })
    }
}

impl Refunds for FakeGateway {
    fn refund<'a>(
        &'a self,
        request: &'a PaymentRequest,
        input: &'a RefundInput,
    ) -> PaymentFuture<'a, Result<RefundResult, GatewayError>> {
        Box::pin(async move {
            let marker = record_call(request, "refund");
            if marker.starts_with(FAIL) {
                return Err(GatewayError::Unavailable("down".into()));
            }
            Ok(RefundResult {
                refund_ref: format!("re_{marker}_{}", input.idempotency_key),
                completed: true,
            })
        })
    }
}

/// Registers the test purposes and gateways like a plugin crate does.
pub struct TestPaymentProviders;

impl ServiceProvider for TestPaymentProviders {
    fn config(&self, config: &mut Config, _env: &Env) {
        let purposes = [
            (
                ProviderOwner::Core,
                TestPurpose {
                    key: LEDGER,
                    refuse: false,
                    orders: false,
                },
            ),
            (
                ProviderOwner::Core,
                TestPurpose {
                    key: REFUSING,
                    refuse: true,
                    orders: false,
                },
            ),
            (
                ProviderOwner::Core,
                TestPurpose {
                    key: ORDERS,
                    refuse: false,
                    orders: true,
                },
            ),
            (
                ProviderOwner::Extension {
                    group: ExtensionGroup::Plugins,
                    key: PLUGIN_KEY.into(),
                },
                TestPurpose {
                    key: PLUGIN_PURPOSE,
                    refuse: false,
                    orders: false,
                },
            ),
        ];
        for (owner, purpose) in purposes {
            register_purpose(config, owner, Arc::new(purpose)).expect("test purpose registers");
        }
        for (order, key, refunds) in [(10, FAKE_PAY, true), (20, COLLECT_ONLY, false)] {
            register_provider(
                config,
                RegisteredProvider::<PaymentCapability> {
                    id: key.to_string(),
                    owner: ProviderOwner::Core,
                    spec_version: 1,
                    order,
                    provider: Arc::new(FakeGateway { key, refunds }) as Arc<dyn PaymentGateway>,
                },
            )
            .expect("test gateway registers");
        }
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The providers of the payment test application.
fn builder() -> ApplicationBuilder {
    Application::configure().with_providers(|providers| {
        providers.add(CoreServiceProvider);
        providers.add(TestPaymentProviders);
        // WHY: the payment link page is a screen of the store's template.
        providers.add(FrontServiceProvider);
        providers.add(ShopServiceProvider);
    })
}

/// The payment test application.
pub fn configure() -> ApplicationBuilder {
    gp247_core::testing::guarded_application(builder(), env!("CARGO_MANIFEST_DIR"))
}

/// The payment test application on the database for tests that need real commits.
pub fn create_concurrent() -> Application {
    gp247_core::testing::guarded_concurrent_application(builder(), env!("CARGO_MANIFEST_DIR")).create()
}

/// Creates the payment test application.
pub fn create_app() -> Application {
    configure().create()
}

/// Creates the payment test application with a secret key (payment links are encrypted with it).
pub fn create_app_with_key() -> Application {
    static KEY: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm));
    configure().with_env("GP247_SECRET_KEY", KEY.as_str()).create()
}

/// The payment test application with a secret key and a plugin storage of its own, where an administrator can register
/// an external service.
pub fn create_app_with_plugin_storage() -> Application {
    let root = scratch_dir("gp247-shop-payment-services");
    let key = laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm);
    configure()
        .with_env("GP247_SECRET_KEY", key)
        .with_env(
            "GP247_PLUGIN_STORAGE",
            root.join("plugins").to_string_lossy().into_owned(),
        )
        .with_env(
            "GP247_EXTENSION_STAGING",
            root.join(".staging").to_string_lossy().into_owned(),
        )
        .create()
}

/// Adds the shop currencies tests use (VND precision 0, USD precision 2).
pub async fn currencies() {
    db::query!(
        "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, symbol_first, thousands, status, is_base, sort)
         VALUES ('Dong', 'VND', 'd', 1, 0, 0, '.', 1, 1, 0), ('Dollar', 'USD', '$', 0.00004, 2, 1, ',', 1, 0, 1)
         ON CONFLICT (code) DO NOTHING"
    )
    .insert()
    .await
    .expect("currencies");
}

/// Manifest of an extension: the bundled test plugin, or the external payment service declaring `features`.
fn manifest(key: &str, tier: &str, features: &[&str]) -> gp247_core::plugin_manager::domain::manifest::Manifest {
    let features = serde_json::to_string(features).expect("features");
    let json = format!(
        r#"{{"manifestVersion":1,"configGroup":"Plugins","configKey":"{key}","configCode":"Payment","version":"1.0.0","tier":"{tier}","platforms":["rust"],"storeScope":"store","capabilities":[{{"name":"payment","version":1,"features":{features}}}]}}"#
    );
    parse(json.as_bytes()).expect("test manifest").manifest
}

/// An extension running everywhere except on `off_store`.
fn running(
    key: &str,
    tier: Tier,
    manifest: gp247_core::plugin_manager::domain::manifest::Manifest,
    off_store: Option<&str>,
) -> ActiveExtension {
    ActiveExtension {
        group: ExtensionGroup::Plugins,
        key: key.into(),
        tier,
        version: Version::parse("1.0.0").expect("version"),
        path: std::path::PathBuf::new(),
        manifest: Arc::new(manifest),
        enabled_globally: true,
        store_flags: off_store
            .map(|s| BTreeMap::from([(s.to_string(), false)]))
            .unwrap_or_default(),
    }
}

/// A snapshot with nothing running.
pub fn nothing() -> Arc<ActiveSnapshot> {
    Arc::new(ActiveSnapshot::new(Vec::new()))
}

/// A snapshot with the test plugin running except on `off_store`.
pub fn with_plugin(off_store: Option<&str>) -> Arc<ActiveSnapshot> {
    Arc::new(ActiveSnapshot::new(vec![running(
        PLUGIN_KEY,
        Tier::Bundled,
        manifest(PLUGIN_KEY, "bundled", &[]),
        off_store,
    )]))
}

/// A snapshot with the external payment service running with `features`.
pub fn with_service(features: &[&str]) -> Arc<ActiveSnapshot> {
    Arc::new(
        ActiveSnapshot::new(vec![running(
            SERVICE_KEY,
            Tier::Service,
            manifest(SERVICE_KEY, "service", features),
            None,
        )])
        .with_service(
            SERVICE_KEY,
            ServiceEndpoint {
                base_url: super::payment_service::BASE.into(),
                allow_private_network: false,
            },
        ),
    )
}

/// The payment context with `snapshot`.
pub async fn context(snapshot: Arc<ActiveSnapshot>) -> PaymentContext {
    PaymentContext::with_snapshot(snapshot).await.expect("payment context")
}

/// A draft for `purpose`, `direction` and `amount` in `currency`, marked with subject id `marker`.
pub fn draft(purpose: &str, direction: &str, amount: &str, currency: &str, marker: &str) -> RequestDraft {
    RequestDraft {
        direction: direction.into(),
        purpose: purpose.into(),
        amount: amount.into(),
        currency: currency.into(),
        subject_id: marker.into(),
        party_name: "Ana Payer".into(),
        party_email: "ana@example.com".into(),
        party_phone: "0900000000".into(),
        description: "Deposit".into(),
        ..RequestDraft::default()
    }
}

/// Creates a request of the root store and reads it back.
pub async fn new_request(context: &PaymentContext, draft: &RequestDraft) -> RequestRow {
    let id = create(context, &StoreId::root(), draft, Some("admin-1"))
        .await
        .expect("database")
        .unwrap_or_else(|problems| panic!("request refused: {problems:?}"));
    find_request(id, None).await.expect("database").expect("request")
}

/// Reads request `id` again.
pub async fn reload(id: i64) -> RequestRow {
    find_request(id, None).await.expect("database").expect("request")
}

/// The admin test application with the test purposes and gateways and a secret key.
pub fn admin_configure() -> ApplicationBuilder {
    static KEY: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm));
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(TestPaymentProviders);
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
        .with_env("GP247_SECRET_KEY", KEY.as_str())
}

/// Creates the admin payment test application.
pub fn admin_create() -> Application {
    admin_configure().create()
}

/// An administrator holding only the permissions `slugs` (seeded by `gp247:seed-payment-request`).
pub async fn staff(username: &str, slugs: &[&str]) -> gp247_core::admin_shell::AdminUser {
    let user = super::admin::admin(username, None).await;
    gp247_shop::payment_request::infrastructure::seed::seed_payment_request()
        .await
        .expect("seed payment request");
    let role = format!("role-{username}");
    db::query!(
        "INSERT INTO gp247_admin_role (name, slug, created_at, updated_at) VALUES ({role}, {role}, now(), now())"
    )
    .insert()
    .await
    .expect("role");
    for &slug in slugs {
        db::query!(
            "INSERT INTO gp247_admin_role_permission (role_id, permission_id, created_at, updated_at)
             SELECT r.id, p.id, now(), now() FROM gp247_admin_role r, gp247_admin_permission p
             WHERE r.slug = {role} AND p.slug = {slug}"
        )
        .insert()
        .await
        .expect("grant");
    }
    let id = user.id.clone();
    db::query!(
        "INSERT INTO gp247_admin_role_user (role_id, user_id, created_at, updated_at)
         SELECT id, {id}, now(), now() FROM gp247_admin_role WHERE slug = {role}"
    )
    .insert()
    .await
    .expect("assign");
    gp247_core::rbac::application::manage::invalidate()
        .await
        .expect("grants cache");
    user
}
