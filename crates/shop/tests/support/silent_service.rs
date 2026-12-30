//! An external service (P2) on a real local port that answers `/manifest` and then leaves every other call unanswered,
//! or answers one of them late: the framework's HTTP fake always answers at once, so it cannot show how long a call
//! waits.
// @aidlc-unit shop-shipping
// @aidlc-unit payment-request
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-story US-payment-request-gateway-capability

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gp247_core::plugin_manager::application::lifecycle_services::ServiceRegistration;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::application::service_signature::{
    HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP, SignedParts, response_method, sign,
};
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::extensions::lifecycle;
use laravel::prelude::*;
use serde_json::Value;

/// Shared key of the silent service.
const SECRET: &str = "silent-service-shared-key-0123456789abcd";

/// An answer the service gives late.
pub struct LateAnswer {
    /// Path answered.
    pub path: &'static str,
    /// Time it takes.
    pub after: Duration,
    /// JSON body.
    pub body: Value,
}

/// The silent service.
pub struct SilentService {
    address: SocketAddr,
    asked: Arc<Mutex<Vec<String>>>,
}

impl SilentService {
    /// Listens on a free local port and serves `manifest`.
    pub fn start(manifest: &Value) -> Self {
        Self::listen(manifest, None)
    }

    /// Same as [`SilentService::start`], with one call answered late.
    pub fn answering_late(manifest: &Value, answer: LateAnswer) -> Self {
        Self::listen(manifest, Some(answer))
    }

    fn listen(manifest: &Value, late: Option<LateAnswer>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local service");
        let address = listener.local_addr().expect("local service address");
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (manifest, paths) = (manifest.to_string(), Arc::clone(&asked));
        std::thread::spawn(move || {
            // WHY kept: a dropped connection would end the call at once instead of leaving it waiting.
            let mut waiting = Vec::new();
            for stream in listener.incoming().flatten() {
                let Some((path, nonce)) = read_head(&stream) else {
                    continue;
                };
                if path == "/manifest" {
                    // WHY dropped: a client that went away shows as a failed registration.
                    send_signed(&stream, &path, &nonce, &manifest).ok();
                    continue;
                }
                if let Ok(mut paths) = paths.lock() {
                    paths.push(path.clone());
                }
                match &late {
                    Some(late) if late.path == path => {
                        let (after, body) = (late.after, late.body.to_string());
                        std::thread::spawn(move || {
                            std::thread::sleep(after);
                            // WHY dropped: a shop that gave up shows as a failed call.
                            send_signed(&stream, &path, &nonce, &body).ok();
                        });
                    }
                    _ => waiting.push(stream),
                }
            }
        });
        Self { address, asked }
    }

    /// Paths of the calls left unanswered, in order.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().map(|paths| paths.clone()).unwrap_or_default()
    }

    /// Waits until the service has received `calls` calls.
    pub async fn received(&self, calls: usize) {
        while self.asked().len() < calls {
            laravel::task::sleep(20.milliseconds()).await;
        }
    }

    /// Registers and approves the service as plugin `key` the way an administrator does, allowed on the private
    /// network.
    pub async fn register(&self, key: &str) {
        let lifecycle = lifecycle().await;
        let registration = ServiceRegistration {
            base_url: format!("http://{}", self.address),
            secret: SECRET.to_string(),
            allow_private_network: true,
        };
        let staged = lifecycle
            .register_service(&registration, &Actor::cli())
            .await
            .expect("register");
        lifecycle
            .approve(ExtensionGroup::Plugins, key, &staged.hash, &Actor::cli())
            .await
            .expect("approve");
    }
}

/// Path and nonce of the request at the start of `stream`; `None` when it is not a request.
fn read_head(stream: &TcpStream) -> Option<(String, String)> {
    let mut lines = BufReader::new(stream).lines().map_while(Result::ok);
    let path = lines.next()?.split(' ').nth(1)?.to_string();
    let nonce = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| {
            line.split_once(": ")
                .map(|(n, v)| (n.to_ascii_lowercase(), v.to_string()))
        })
        .find(|(name, _)| name.eq_ignore_ascii_case(HEADER_NONCE))?
        .1;
    Some((path, nonce))
}

/// Sends `body` as a signed `200` to the request for `path` that carried `nonce`.
fn send_signed(mut stream: &TcpStream, path: &str, nonce: &str, body: &str) -> std::io::Result<()> {
    // WHY the system clock: this thread runs outside the application, whose clock needs its context.
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let timestamp = i64::try_from(since.as_secs()).unwrap_or_default();
    let signature = sign(
        SECRET,
        &SignedParts {
            method: &response_method(200),
            path_and_query: path,
            timestamp,
            nonce,
            body: body.as_bytes(),
        },
    );
    write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\
         {HEADER_TIMESTAMP}: {timestamp}\r\n{HEADER_NONCE}: {nonce}\r\n{HEADER_SIGNATURE}: {signature}\r\n\r\n{body}",
        body.len()
    )
}
