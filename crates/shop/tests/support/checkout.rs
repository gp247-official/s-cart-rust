//! Helpers of the checkout Feature-Tests: an application with a way to pay outside the site, a payment gateway and a
//! carrier whose behaviour a test turns at will, a plugin told about placed orders, and the browser of a shopper walking
//! through the plain forms.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gp247_core::plugin_manager::application::capabilities::{ProviderOwner, RegisteredProvider, register_provider};
use gp247_shop::payment::{
    CheckoutInfo, CollectInput, CollectResult, Collects, GatewayError, PaymentCapability, PaymentFuture,
    PaymentGateway, PaymentRequest,
};
use gp247_shop::payment_request::application::ledger::{MovementInput, record_movement};
use gp247_shop::payment_request::application::service::PaymentContext;
use gp247_shop::payment_request::domain::model::MovementMethod;
use gp247_shop::shipping::{
    Money, ProviderError, ProviderFuture, RateRequest, RateResult, ShippingCapability, ShippingProvider, ShippingRate,
};
use gp247_shop::shop_admin::application::hooks::HookFuture;
use gp247_shop::shop_admin::application::order::hooks::{OrderStatusHook, PlacedOrder, StatusChange, order_hooks};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::numeric::Decimal;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::storefront::setting;

/// Payment outside the site.
pub const CASH: &str = "TestCash";
/// Payment through a gateway.
pub const ONLINE: &str = "TestOnline";
/// What [`CASH`] tells the shopper.
pub const CASH_NOTE: &str = "Give the driver the exact amount.";
/// The carrier.
pub const CARRIER: &str = "TestPost";

/// [`ONLINE`] answers.
pub const UP: u8 = 0;
/// [`ONLINE`] refuses.
pub const REFUSES: u8 = 1;
/// [`ONLINE`] does not answer.
pub const DOWN: u8 = 2;

// WHY statics: providers are built by the application, and every test runs in a process (nextest) of its own.
/// How [`ONLINE`] behaves.
pub static GATEWAY: AtomicU8 = AtomicU8::new(UP);
/// Sessions opened at [`ONLINE`], by idempotency key.
static SESSIONS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// What the carrier charges, in US cents.
pub static FEE_CENTS: AtomicI64 = AtomicI64::new(300);
/// Whether the carrier offers anything.
pub static DELIVERS: AtomicBool = AtomicBool::new(true);
/// Orders the plugin was told about.
static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Times the plugin still fails.
pub static PLUGIN_FAILURES: AtomicUsize = AtomicUsize::new(0);

/// `(idempotency key, address to come back to)` of every call to the gateway.
pub fn gateway_calls() -> Vec<(String, String)> {
    SESSIONS.lock().expect("sessions").clone()
}

/// Orders the plugin was told about, in order.
pub fn told() -> Vec<String> {
    TOLD.lock().expect("told").clone()
}

/// A way to pay: outside the site, or online.
struct TestGateway {
    key: &'static str,
    offline: bool,
}

impl PaymentGateway for TestGateway {
    fn key(&self) -> &str {
        self.key
    }

    fn label_key(&self) -> &str {
        self.key
    }

    fn settles_offline(&self) -> bool {
        self.offline
    }

    fn checkout_info<'a>(&'a self, _store: &'a str) -> PaymentFuture<'a, CheckoutInfo> {
        Box::pin(async move {
            CheckoutInfo {
                note: if self.offline { CASH_NOTE.into() } else { String::new() },
                ..CheckoutInfo::default()
            }
        })
    }

    fn collector(&self) -> Option<&dyn Collects> {
        (!self.offline).then_some(self as &dyn Collects)
    }
}

impl Collects for TestGateway {
    fn collect<'a>(
        &'a self,
        request: &'a PaymentRequest,
        input: &'a CollectInput,
    ) -> PaymentFuture<'a, Result<CollectResult, GatewayError>> {
        Box::pin(async move {
            SESSIONS
                .lock()
                .expect("sessions")
                .push((input.idempotency_key.clone(), input.return_url.clone()));
            match GATEWAY.load(Ordering::SeqCst) {
                REFUSES => Err(GatewayError::Refused("declined".into())),
                DOWN => Err(GatewayError::Unavailable("down".into())),
                _ => Ok(CollectResult {
                    redirect_url: format!("https://pay.example/{}/{}", request.id, input.amount),
                    session_ref: format!("cs_{}", request.id),
                }),
            }
        })
    }
}

/// The carrier: one delivery at [`FEE_CENTS`], none while it does not deliver.
struct Post;

impl ShippingProvider for Post {
    fn rates<'a>(&'a self, _request: &'a RateRequest) -> ProviderFuture<'a, RateResult> {
        Box::pin(async move {
            if !DELIVERS.load(Ordering::SeqCst) {
                return Err(ProviderError::new("refused", "no delivery"));
            }
            let cents = FEE_CENTS.load(Ordering::SeqCst);
            Ok(RateResult {
                rates: vec![ShippingRate {
                    service_code: "std".into(),
                    title: "Standard post".into(),
                    amount: Money::parse(&format!("{}.{:02}", cents / 100, cents % 100), "USD"),
                    eta_min_days: Some(2),
                    eta_max_days: Some(4),
                    expires_at: None,
                    meta: Default::default(),
                }],
                errors: Vec::new(),
            })
        })
    }
}

/// A plugin told about placed orders.
struct Crm;

impl OrderStatusHook for Crm {
    fn key(&self) -> &str {
        "crm"
    }

    fn on_status_changed<'a>(&'a self, _change: &'a StatusChange) -> HookFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }

    fn on_placed<'a>(&'a self, order: &'a PlacedOrder) -> HookFuture<'a, ()> {
        Box::pin(async move {
            let left = PLUGIN_FAILURES.load(Ordering::SeqCst);
            if left > 0 {
                PLUGIN_FAILURES.store(left - 1, Ordering::SeqCst);
                return Err(laravel::Error::msg("the plugin is down"));
            }
            TOLD.lock().expect("told").push(order.id.clone());
            Ok(())
        })
    }
}

/// Registers all of them the way plugin crates do.
pub struct CheckoutProviders;

impl ServiceProvider for CheckoutProviders {
    fn config(&self, config: &mut Config, _env: &Env) {
        for (order, key, offline) in [(10, CASH, true), (20, ONLINE, false)] {
            register_provider(
                config,
                RegisteredProvider::<PaymentCapability> {
                    id: key.into(),
                    owner: ProviderOwner::Core,
                    spec_version: 1,
                    order,
                    provider: Arc::new(TestGateway { key, offline }),
                },
            )
            .expect("the gateway registers");
        }
        register_provider(
            config,
            RegisteredProvider::<ShippingCapability> {
                id: CARRIER.into(),
                owner: ProviderOwner::Core,
                spec_version: 1,
                order: 0,
                provider: Arc::new(Post),
            },
        )
        .expect("the carrier registers");
        order_hooks(config).status_hook(Arc::new(Crm));
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The customer test application with ways to pay, a carrier and a plugin.
pub fn configure() -> ApplicationBuilder {
    super::customer::configure().with_providers(|providers| {
        providers.add(CheckoutProviders);
    })
}

/// Creates the application of [`configure`].
pub fn create() -> Application {
    configure().create()
}

/// A shop open for orders, delivering its goods.
pub async fn checkout_ready() {
    super::customer::customers_ready().await;
    setting("use_shipping", "1").await;
    setting("use_payment", "1").await;
}

/// The browser of one shopper.
#[derive(Clone)]
pub struct Browser {
    app: Application,
    last: Option<Arc<TestResponse>>,
    ip: Ipv4Addr,
}

/// Shoppers so far; each browser calls from an address of its own, as the rate limits count by address.
static SHOPPERS: AtomicU16 = AtomicU16::new(1);

/// The address of the next shopper.
fn next_address() -> Ipv4Addr {
    let [high, low] = SHOPPERS.fetch_add(1, Ordering::SeqCst).to_be_bytes();
    Ipv4Addr::new(10, 20, high, low)
}

/// The value of the field `name` of the page `html`.
pub fn field(html: &str, name: &str) -> String {
    let start = html
        .find(&format!(r#"name="{name}" value=""#))
        .unwrap_or_else(|| panic!("no field {name} on the page"));
    html[start..].split('"').nth(3).unwrap_or_default().to_string()
}

/// Where `response` sends the browser, without the host of the store and the suffix of its pages.
#[track_caller]
pub fn goes_to(response: &Arc<TestResponse>) -> String {
    assert_eq!(response.status(), 303, "a redirect");
    let location = response.header("location").unwrap_or_default();
    location.replace("http://localhost", "").replace(".html", "")
}

impl Browser {
    /// A shopper nobody knows.
    pub fn new(app: &Application) -> Self {
        Self {
            app: app.clone(),
            last: None,
            ip: next_address(),
        }
    }

    /// A signed-in customer.
    pub async fn of(app: &Application, email: &str) -> Self {
        Self {
            app: app.clone(),
            last: Some(Arc::new(super::customer::signed_in(app, email).await)),
            ip: next_address(),
        }
    }

    fn keep(&mut self, response: TestResponse) -> Arc<TestResponse> {
        let response = Arc::new(response);
        self.last = Some(response.clone());
        response
    }

    /// Opens `path`.
    pub async fn get(&mut self, path: &str) -> Arc<TestResponse> {
        let mut request = self.app.get(path).with_ip(self.ip);
        if let Some(last) = &self.last {
            request = request.with_cookies_from(last);
        }
        let response = request.await;
        self.keep(response)
    }

    /// Sends a form.
    pub async fn post(&mut self, path: &str, form: &[(&str, &str)]) -> Arc<TestResponse> {
        let mut request = self.app.post(path).with_ip(self.ip);
        if let Some(last) = &self.last {
            request = request.with_cookies_from(last);
        }
        let response = request.form(form.to_vec()).await;
        self.keep(response)
    }

    /// Puts `qty` of `product` in the cart.
    pub async fn add(&mut self, product: &str, qty: &str) {
        self.post("/cart_add", &[("product_id", product), ("qty", qty)])
            .await
            .assert_status(303);
    }

    /// Answers the address step with a complete address, changed by `changes`.
    pub async fn address(&mut self, changes: &[(&'static str, &'static str)]) -> Arc<TestResponse> {
        let mut form = BTreeMap::from([
            ("step", "address"),
            ("first_name", "Ana"),
            ("last_name", "Lee"),
            ("email", "ana@example.com"),
            ("phone", "0901234567"),
            ("address1", "1 Main St"),
            ("country", "US"),
            ("comment", "Ring twice"),
        ]);
        form.extend(changes.iter().copied());
        let form: Vec<(&str, &str)> = form.into_iter().collect();
        self.post("/checkout-process", &form).await
    }

    /// Takes the only delivery offered.
    pub async fn delivery(&mut self) {
        let page = self.get("/checkout?step=shipping").await;
        page.assert_ok();
        let rate = field(&page.text(), "shippingMethod");
        self.post("/checkout-process", &[("step", "shipping"), ("shippingMethod", &rate)])
            .await
            .assert_status(303);
    }

    /// Chooses the way to pay.
    pub async fn payment(&mut self, key: &str) {
        let next = self
            .post("/checkout-process", &[("step", "payment"), ("paymentMethod", key)])
            .await;
        assert_eq!(goes_to(&next), "/checkout-confirm");
    }

    /// Answers every step and opens the confirmation page; returns the fields of its form.
    pub async fn confirm(&mut self, payment: &str) -> Confirmed {
        self.address(&[]).await.assert_status(303);
        self.delivery().await;
        self.payment(payment).await;
        self.confirmation().await
    }

    /// Opens the confirmation page; returns the fields of its form.
    pub async fn confirmation(&mut self) -> Confirmed {
        let page = self.get("/checkout-confirm").await;
        page.assert_ok();
        let html = page.text();
        Confirmed {
            token: field(&html, "checkout_token"),
            mark: field(&html, "quote_mark"),
            html,
        }
    }

    /// Presses the button of the confirmation page.
    pub async fn place(&mut self, confirmed: &Confirmed) -> Arc<TestResponse> {
        self.post(
            "/order-add",
            &[
                ("checkout_token", confirmed.token.as_str()),
                ("quote_mark", confirmed.mark.as_str()),
            ],
        )
        .await
    }

    /// Buys what is in the cart, paying with `payment`; returns the order.
    pub async fn buy(&mut self, payment: &str) -> Order {
        let confirmed = self.confirm(payment).await;
        self.place(&confirmed).await.assert_status(303);
        order_of(&confirmed.token).await.expect("the order was placed")
    }
}

/// What the confirmation page showed.
#[derive(Clone)]
pub struct Confirmed {
    /// One-time token.
    pub token: String,
    /// Mark of the figures.
    pub mark: String,
    /// The page.
    pub html: String,
}

/// An order as it was saved.
#[derive(Debug, Clone, db::FromRow)]
pub struct Order {
    pub id: String,
    pub customer_id: String,
    pub email: String,
    pub address1: String,
    pub comment: String,
    pub status: i32,
    pub payment_status: i32,
    pub payment_method: Option<String>,
    pub shipping_method: Option<String>,
    pub currency: String,
    pub subtotal: Decimal,
    pub tax: Decimal,
    pub shipping: Decimal,
    pub total: Decimal,
    pub received: Decimal,
    pub balance: Decimal,
    pub channel: String,
}

/// The orders matching `condition` of one column.
async fn orders(token: Option<&str>, id: Option<&str>) -> Vec<Order> {
    let token = token.map(|token| format!("web:{token}"));
    db::query!(
        "SELECT id, COALESCE(customer_id, '0') AS customer_id, COALESCE(email, '') AS email,
                COALESCE(address1, '') AS address1, COALESCE(comment, '') AS comment, status, payment_status,
                payment_method, shipping_method, currency, subtotal, tax, shipping, total, received, balance,
                COALESCE(channel, '') AS channel
         FROM gp247_shop_order
         WHERE ({token}::text IS NULL OR checkout_token = {token}) AND ({id}::text IS NULL OR id = {id})
         ORDER BY id"
    )
    .select_as::<Order>()
    .await
    .expect("orders")
}

/// Every order.
pub async fn all_orders() -> Vec<Order> {
    orders(None, None).await
}

/// The order checkout `token` made.
pub async fn order_of(token: &str) -> Option<Order> {
    orders(Some(token), None).await.into_iter().next()
}

/// Order `id` as it is now.
pub async fn order(id: &str) -> Order {
    orders(None, Some(id)).await.into_iter().next().expect("order")
}

/// What is left of product `id`, and how many were sold.
pub async fn stock(id: &str) -> (Decimal, Decimal) {
    super::order::stock(id).await
}

/// A decimal.
pub fn d(text: &str) -> Decimal {
    text.parse().expect("decimal")
}

/// Payment requests of order `id`: `(id, status, amount)`, oldest first.
pub async fn requests(id: &str) -> Vec<(i64, String, Decimal)> {
    db::query!(
        "SELECT id, status, amount FROM gp247_payment_request
         WHERE purpose = 'order.checkout' AND subject_type = 'shop_order' AND subject_id = {id} ORDER BY id"
    )
    .select_as()
    .await
    .expect("payment requests")
}

/// The gateway says request `id` was paid `amount`.
pub async fn gateway_paid(id: i64, amount: &str) {
    let context = PaymentContext::load().await.expect("payment context");
    let input = MovementInput {
        kind: None,
        amount: d(amount),
        gateway: ONLINE.into(),
        gateway_ref: Some(format!("pi_{id}_{amount}")),
        method: MovementMethod::Gateway,
        reference: None,
        paid_at: None,
        admin_id: None,
        note: None,
        metadata: Default::default(),
        confirmed: true,
        refund_of: None,
    };
    record_movement(&context, id, &input)
        .await
        .expect("database")
        .unwrap_or_else(|rule| panic!("the money was refused: {rule:?}"));
}

/// Status of the side effects of placed order `id`.
pub async fn placed_status(id: &str) -> String {
    db::query!("SELECT status FROM gp247_shop_order_effect WHERE order_id = {id} AND kind = 'placed'")
        .scalar::<String>()
        .await
        .expect("effect")
        .expect("effect row")
}
