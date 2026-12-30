//! The `database` session driver of the framework with a limit on new visitor sessions
//! (ADR-compat-foundation-visitor-session-limit).
//!
//! WHY a whole store: the framework offers its drivers by name only, so its own cannot be wrapped. Queries and their
//! reasons are those of `laravel::session`'s database store; compare the two at every framework upgrade.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-visitor-session-limit
// @aidlc-adr ADR-compat-foundation-visitor-session-limit

use std::time::Duration;

use laravel::container::Registrar;
use laravel::context;
use laravel::db::{self, Builder, col, values};
use laravel::session::{Identity, SessionStore, Write};
use laravel::time::Timestamp;

use super::provider::CoreConfig;
use crate::compat_foundation::application::session_limit::NewSessions;

/// Name of the mark [`keep_session`] leaves in the request.
const KEPT: &str = "gp247_keep_session";

/// Has the session of this request stored whatever the limit says: somebody signed in or out, and its ID changed.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
pub fn keep_session() {
    context::add_hidden(KEPT, true);
}

/// Sessions in a table, new ones of visitors limited by network.
struct LimitedSessions {
    connection: Option<String>,
    table: String,
    new: NewSessions,
}

/// Puts the limited store in place of the framework's `database` driver.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-visitor-session-limit
pub fn register(app: &mut Registrar) {
    app.sessions().extend("database", |app| async move {
        let session = &app.config().session;
        Ok(LimitedSessions {
            connection: session.connection.clone(),
            table: session.table.clone(),
            new: NewSessions::new(app.config().section::<CoreConfig>().sessions_per_minute),
        })
    });
}

impl LimitedSessions {
    /// The table of sessions.
    fn sessions(&self) -> laravel::Result<Builder> {
        let connection = match &self.connection {
            Some(name) => db::connection(name)?,
            None => db::default_connection()?,
        };
        Ok(connection.table(self.table.as_str()))
    }
}

impl SessionStore for LimitedSessions {
    async fn read(&self, id: &str, lifetime: Duration) -> laravel::Result<Option<String>> {
        // WHY the write connection: a replica may not have the write of the previous request yet.
        self.sessions()?
            .filter(col("id").eq(id) & col("last_activity").ge(idle_since(lifetime)))
            .use_write_connection()
            .value("payload")
            .await
    }

    async fn write(
        &self,
        id: &str,
        payload: String,
        _lifetime: Duration,
        identity: &Identity,
        write: Write,
    ) -> laravel::Result<()> {
        // WHY never at a sign-in: it moves the session to a new ID and has limits of its own; the old one is gone already, so
        // the visitor would lose the sign-in and the cart. The framework only knows administrators; the storefront says it
        // of its customers.
        if matches!(write, Write::New)
            && identity.user_id().is_none()
            && context::get_hidden::<bool>(KEPT).is_none()
            && let Some(ip) = identity.ip_address()
            && !self.new.admits(ip, laravel::now().timestamp().as_second())
        {
            tracing::debug!(%ip, "visitor session not kept: too many new ones from this address");
            return Ok(());
        }
        let row = values! {
            user_id: identity.user_id().map(user_id_text),
            ip_address: identity.ip_address().map(|ip| ip.to_string()),
            user_agent: identity.user_agent(),
            payload: payload,
            last_activity: Timestamp::now(),
        };
        match write {
            // WHY only a stored one: a request in flight during a sign-out must not bring its session back.
            Write::Existing => {
                self.sessions()?.filter(col("id").eq(id)).update(row).await?;
            }
            Write::New => {
                let updates = ["user_id", "ip_address", "user_agent", "payload", "last_activity"];
                self.sessions()?.upsert(row.set("id", id), ["id"], updates).await?;
            }
        }
        Ok(())
    }

    async fn destroy(&self, id: &str) -> laravel::Result<()> {
        self.sessions()?.filter(col("id").eq(id)).delete().await?;
        Ok(())
    }

    async fn destroy_others(&self, user_id: &serde_json::Value, except: &str) -> laravel::Result<()> {
        self.sessions()?
            .filter(col("user_id").eq(user_id_text(user_id)) & col("id").ne(except))
            .delete()
            .await?;
        Ok(())
    }

    async fn collect_garbage(&self, lifetime: Duration) -> laravel::Result<()> {
        self.sessions()?
            .filter(col("last_activity").lt(idle_since(lifetime)))
            .delete()
            .await?;
        Ok(())
    }
}

/// A user's ID as the `user_id` column holds it: GP247 keeps it as text (`AU-…`).
fn user_id_text(id: &serde_json::Value) -> String {
    id.as_str().map_or_else(|| id.to_string(), str::to_owned)
}

/// The last activity before which a session has expired.
fn idle_since(lifetime: Duration) -> Timestamp {
    Timestamp::now().checked_sub(lifetime).unwrap_or(Timestamp::MIN)
}
