//! An application of a shopper: it keeps the token of their cart or of their account and calls the REST API.
// @aidlc-unit api-commerce

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicU16, Ordering};

use gp247_core::compat_foundation::application::api::switches::turn;
use gp247_shop::api_commerce::infrastructure::gates::ORDERING;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Map, Value, json};

use super::customer::PASSWORD;

/// Shoppers so far; each calls from an address of its own.
static BUYERS: AtomicU16 = AtomicU16::new(1);

/// Path of a route of the shop's API.
pub fn front(path: &str) -> String {
    format!("/api/v2/front{path}")
}

/// Lets applications order, which a new site does not.
pub async fn open_ordering() {
    assert!(turn(ORDERING.key, true).await.expect("save the switch"));
}

/// One shopper with an application.
#[derive(Clone)]
pub struct Buyer {
    pub app: Application,
    /// Token of the account.
    pub account: Option<String>,
    /// Token of a guest's cart.
    pub cart: Option<String>,
    pub ip: Ipv4Addr,
}

impl Buyer {
    /// A guest nobody knows.
    pub fn new(app: &Application) -> Self {
        let [high, low] = BUYERS.fetch_add(1, Ordering::SeqCst).to_be_bytes();
        Self {
            app: app.clone(),
            account: None,
            cart: None,
            ip: Ipv4Addr::new(10, 30, high, low),
        }
    }

    /// The customer `email`, signed in.
    pub async fn of(app: &Application, email: &str) -> Self {
        let mut buyer = Self::new(app);
        buyer.sign_in(email).await;
        buyer
    }

    /// Signs in, with the token of the cart when there is one; returns the answer.
    pub async fn sign_in(&mut self, email: &str) -> Value {
        let answer = self
            .send(
                "POST",
                "/login",
                Some(json!({ "email": email, "password": PASSWORD })),
                &[],
            )
            .await;
        let data = self.data(&answer, 200);
        self.account = Some(data["access_token"].as_str().expect("a token").to_owned());
        self.cart = None;
        data
    }

    /// Calls `path`, with more headers.
    pub async fn send(&self, method: &str, path: &str, body: Option<Value>, headers: &[(&str, &str)]) -> TestResponse {
        let mut request = self
            .app
            .request(method.parse().expect("a method"), front(path))
            .with_ip(self.ip);
        if let Some(token) = &self.account {
            request = request.token(token);
        }
        if let Some(token) = &self.cart {
            request = request.header("x-cart-token", token);
        }
        for (name, value) in headers {
            request = request.header(name, value);
        }
        match body {
            Some(body) => request.json(body).await,
            None => request.await,
        }
    }

    /// `data` of `answer`, which must have `status`; a cart token told with it is kept.
    #[track_caller]
    pub fn data(&mut self, answer: &TestResponse, status: u16) -> Value {
        let body: Value = serde_json::from_str(&answer.text()).expect("a JSON answer");
        assert_eq!(answer.status().as_u16(), status, "{body}");
        if let Some(token) = answer.header("x-cart-token") {
            self.cart = Some(token.to_owned());
        }
        body["data"].clone()
    }

    /// Reads `path`.
    pub async fn get(&mut self, path: &str) -> Value {
        let answer = self.send("GET", path, None, &[]).await;
        self.data(&answer, 200)
    }

    /// Sends `body` to `path`.
    pub async fn put(&mut self, path: &str, body: Value) -> Value {
        let answer = self.send("PUT", path, Some(body), &[]).await;
        self.data(&answer, 200)
    }

    /// Puts `qty` of `product` in the cart.
    pub async fn add(&mut self, product: &str, qty: u32) -> Value {
        let answer = self
            .send(
                "POST",
                "/cart/items",
                Some(json!({ "product_id": product, "qty": qty })),
                &[],
            )
            .await;
        self.data(&answer, 201)
    }

    /// Gives a complete address, changed by `changes`.
    pub async fn address(&mut self, changes: Value) -> Value {
        let mut address = json!({
            "first_name": "Ana", "last_name": "Lee", "email": "ana@example.com", "phone": "0901234567",
            "address1": "1 Main St", "country": "US", "comment": "Ring twice",
        });
        let changes: Map<String, Value> = serde_json::from_value(changes).expect("fields");
        for (name, value) in changes {
            address[name] = value;
        }
        self.put("/checkout/address", address).await
    }

    /// Takes the only delivery offered.
    pub async fn delivery(&mut self) -> Value {
        let offered = self.get("/checkout/shipping-methods").await;
        let rate = offered["rates"][0]["id"].clone();
        self.put("/checkout/shipping-method", json!({ "rate_id": rate })).await
    }

    /// Answers every step and reads the totals.
    pub async fn ready(&mut self, payment: &str) -> Value {
        self.address(json!({})).await;
        self.delivery().await;
        self.put("/checkout/payment-method", json!({ "key": payment })).await;
        self.get("/checkout/totals").await
    }

    /// Asks for the order with `key`.
    pub async fn place_with(&self, key: &str, body: Value) -> TestResponse {
        self.send("POST", "/checkout/place", Some(body), &[("idempotency-key", key)])
            .await
    }

    /// Buys what is in the cart.
    pub async fn buy(&mut self, payment: &str, key: &str) -> Value {
        self.ready(payment).await;
        let answer = self.place_with(key, json!({})).await;
        self.data(&answer, 201)
    }
}

/// The figure `code` of totals.
pub fn figure(totals: &Value, code: &str) -> Value {
    totals["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .find(|line| line["code"] == code)
        .map_or(Value::Null, |line| line["value"].clone())
}
