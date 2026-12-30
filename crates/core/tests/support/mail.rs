//! A fake SMTP server on `127.0.0.1` for the mail tests (nothing leaves the machine) and a writer of the Email & SMTP
//! settings, so a test can point a store at it.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-mail-delivery-hardening

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use laravel::db;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// How the fake server answers.
#[derive(Debug, Clone)]
pub struct Script {
    /// Advertise `AUTH PLAIN`.
    pub auth: bool,
    /// Reply to `AUTH`.
    pub auth_reply: &'static str,
    /// Reply to each `RCPT TO`.
    pub rcpt_reply: &'static str,
}

impl Default for Script {
    /// Accepts everything.
    fn default() -> Self {
        Self {
            auth: true,
            auth_reply: "235 2.7.0 Authentication successful",
            rcpt_reply: "250 2.1.5 OK",
        }
    }
}

/// One connection: the commands the client sent (in order) and the message of `DATA`.
#[derive(Debug, Clone, Default)]
pub struct Session {
    /// Command lines, without CRLF.
    pub commands: Vec<String>,
    /// The message, dot-unstuffed, without the final dot.
    pub data: String,
}

impl Session {
    /// Whether a command starting with `prefix` (case-insensitive) was sent.
    pub fn sent(&self, prefix: &str) -> bool {
        self.commands
            .iter()
            .any(|command| command.to_ascii_uppercase().starts_with(&prefix.to_ascii_uppercase()))
    }

    /// Every command starting with `prefix` (case-insensitive).
    pub fn all(&self, prefix: &str) -> Vec<String> {
        self.commands
            .iter()
            .filter(|command| command.to_ascii_uppercase().starts_with(&prefix.to_ascii_uppercase()))
            .cloned()
            .collect()
    }
}

/// A fake SMTP server listening on a free port of `127.0.0.1`.
pub struct FakeSmtp {
    address: SocketAddr,
    sessions: Arc<Mutex<Vec<Session>>>,
}

impl FakeSmtp {
    /// Starts the server answering with `script`.
    pub async fn start(script: Script) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind fake SMTP server");
        let address = listener.local_addr().expect("fake SMTP address");
        let sessions = Arc::new(Mutex::new(Vec::new()));
        let recorded = sessions.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let recorded = recorded.clone();
                let script = script.clone();
                tokio::spawn(async move {
                    let session = serve(stream, &script).await;
                    recorded.lock().unwrap_or_else(PoisonError::into_inner).push(session);
                });
            }
        });
        Self { address, sessions }
    }

    /// Port it listens on.
    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// Finished connections, in order.
    pub fn sessions(&self) -> Vec<Session> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The finished connections once there are `count` of them (a connection is recorded when the client hangs up,
    /// just after the send returned).
    pub async fn wait_for(&self, count: usize) -> Vec<Session> {
        for _ in 0..100 {
            let sessions = self.sessions();
            if sessions.len() >= count {
                return sessions;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("expected {count} SMTP connection(s), got {:?}", self.sessions());
    }

    /// The only connection.
    pub async fn session(&self) -> Session {
        let sessions = self.wait_for(1).await;
        assert_eq!(sessions.len(), 1, "expected one SMTP connection, got {sessions:?}");
        sessions[0].clone()
    }
}

/// Answers one client until it quits or hangs up.
async fn serve(stream: tokio::net::TcpStream, script: &Script) -> Session {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read);
    let mut session = Session::default();
    let reply = async |write: &mut tokio::net::tcp::OwnedWriteHalf, text: &str| {
        let _ = write.write_all(format!("{text}\r\n").as_bytes()).await;
    };
    reply(&mut write, "220 fake.test ESMTP").await;
    let mut line = String::new();
    loop {
        line.clear();
        if lines.read_line(&mut line).await.unwrap_or(0) == 0 {
            break;
        }
        let command = line.trim_end_matches(['\r', '\n']).to_string();
        session.commands.push(command.clone());
        let verb = command.split(' ').next().unwrap_or_default().to_ascii_uppercase();
        match verb.as_str() {
            "EHLO" => {
                let extensions = if script.auth { "250-AUTH PLAIN\r\n" } else { "" };
                reply(
                    &mut write,
                    &format!("250-fake.test\r\n{extensions}250-8BITMIME\r\n250 SMTPUTF8"),
                )
                .await;
            }
            "HELO" | "MAIL" | "RSET" | "NOOP" => reply(&mut write, "250 2.0.0 OK").await,
            "AUTH" => reply(&mut write, script.auth_reply).await,
            "RCPT" => reply(&mut write, script.rcpt_reply).await,
            "DATA" => {
                reply(&mut write, "354 End data with <CR><LF>.<CR><LF>").await;
                let mut data = String::new();
                loop {
                    line.clear();
                    if lines.read_line(&mut line).await.unwrap_or(0) == 0 {
                        break;
                    }
                    if line == ".\r\n" {
                        break;
                    }
                    data.push_str(line.strip_prefix('.').unwrap_or(&line));
                }
                session.data = data;
                reply(&mut write, "250 2.0.0 Ok: queued as FAKE1").await;
            }
            "QUIT" => {
                reply(&mut write, "221 2.0.0 Bye").await;
                break;
            }
            _ => reply(&mut write, "502 5.5.2 Command not recognized").await,
        }
    }
    session
}

/// Saves setting `key` of form code `code` for `store` (encrypted when `secret`), as the Email & SMTP form does, and
/// tells every process the store's configuration changed (rolled back with the test).
pub async fn save_setting(store: &str, code: &str, key: &str, value: &str, secret: bool) {
    let repository = laravel::resolve::<CoreConfigRepository>()
        .await
        .expect("configuration repository");
    let stored = if secret {
        repository.seal(value).expect("seal secret (GP247_SECRET_KEY set)")
    } else {
        value.to_string()
    };
    let security = i32::from(secret);
    db::query!("DELETE FROM gp247_admin_config WHERE store_id = {store} AND key = {key}")
        .update()
        .await
        .expect("delete setting");
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, security, store_id) VALUES ('', {code}, {key}, {stored}, {security}, {store})"
    )
    .insert()
    .await
    .expect("insert setting");
    repository
        .invalidate(&StoreId::parse(store).expect("store id"))
        .await
        .expect("invalidate configuration");
}

/// Points the root store at `smtp` with SMTP on, as account `user` / `password` (blank: no account), security
/// `security` (`ssl`, `tls` or blank).
pub async fn use_smtp(port: u16, user: &str, password: &str, security: &str) {
    save_setting("0", "env_mail", "smtp_mode", "1", false).await;
    save_setting("1", "smtp_config", "smtp_host", "127.0.0.1", false).await;
    save_setting("1", "smtp_config", "smtp_port", &port.to_string(), false).await;
    save_setting("1", "smtp_config", "smtp_security", security, false).await;
    save_setting("1", "smtp_config", "smtp_user", user, false).await;
    if !password.is_empty() {
        save_setting("1", "smtp_config", "smtp_password", password, true).await;
    }
}
