//! API sessions: one row of `gp247_api_session` for every sign-in of an application, the access token it answers to and,
//! when the application asked for it, a refresh token that works once and is replaced by the next.
//!
//! Tokens are random texts kept as SHA-256 only. Each access token also carries a mark made from its owner's password hash,
//! so a new password — from whichever screen, mail link or command — ends every session without anybody having to say so.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-token-lifetime
// @aidlc-story US-CMP-api-refresh-token-rotation
// @aidlc-story US-CMP-api-session-management
// @aidlc-story US-CMP-api-admin-password-revokes-sessions
// @aidlc-adr ADR-compat-foundation-api-token-model

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use super::config::TokenLife;
use super::failure::ApiFailure;
use crate::compat_foundation::application::keyed_mac::{keyed_mac, keyed_mac_matches};
use crate::plugin_manager::application::verifier::sha256_hex;

/// First characters of every access token, so a scanner of leaked secrets recognizes one.
pub const ACCESS_PREFIX: &str = "gp247_at_";
/// First characters of every refresh token.
pub const REFRESH_PREFIX: &str = "gp247_rt_";
/// Random letters and digits after the prefix.
const RANDOM_LENGTH: usize = 48;
/// Purpose of the mark, so no other code of the site passes for one.
const MARK: &str = "api-session";
/// Seconds within which a refresh token sent twice counts as one request repeated, not as a theft.
const REPEAT_SECONDS: i64 = 10;
/// Seconds between two notes of when a session was last used.
const TOUCH_SECONDS: i64 = 60;
/// Days a session is kept after it ended.
const KEEP_DAYS: i64 = 7;
/// Sessions removed per statement.
const PRUNE_BATCH: i64 = 1_000;
/// Longest values of the columns.
const NAME_MAX: usize = 100;
const IP_MAX: usize = 45;
const USER_AGENT_MAX: usize = 255;

/// Whose tokens they are: a token opens only the routes of its own audience.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiAudience {
    /// Administrators.
    Admin,
    /// Customers of the shop.
    Customer,
    /// AI agents working for an administrator.
    Mcp,
}

impl ApiAudience {
    /// The audience as stored.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Customer => "customer",
            Self::Mcp => "mcp",
        }
    }

    /// The kind of account behind it, as stored.
    const fn account(self) -> &'static str {
        match self {
            Self::Admin | Self::Mcp => "admin",
            Self::Customer => "customer",
        }
    }
}

/// The account tokens are issued to.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
#[derive(Clone)]
pub struct ApiOwner {
    /// Audience of the account.
    pub audience: ApiAudience,
    /// Account id.
    pub id: String,
    /// Hash of its password as stored now.
    pub password_hash: String,
}

impl ApiOwner {
    /// The mark of the credentials as they are now.
    fn mark(&self) -> laravel::Result<String> {
        keyed_mac(MARK, &[self.audience.as_str(), &self.id, &self.password_hash])
    }

    /// Whether `mark` was made from these credentials.
    fn made(&self, mark: &str) -> laravel::Result<bool> {
        keyed_mac_matches(MARK, &[self.audience.as_str(), &self.id, &self.password_hash], mark)
    }
}

/// The application signing in, for the list of sessions.
#[derive(Debug, Clone, Default)]
pub struct ApiClient {
    /// Name the application gave itself; its user agent when it gave none.
    pub name: Option<String>,
    /// Address it called from.
    pub ip: String,
    /// User agent it sent.
    pub user_agent: String,
}

/// The tokens of a session, given out once.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-refresh-token-rotation
#[derive(Clone, Serialize)]
pub struct IssuedTokens {
    /// Token of the `Authorization: Bearer` header.
    pub access_token: String,
    /// Always `Bearer`.
    pub token_type: &'static str,
    /// What the token is for.
    pub scopes: [&'static str; 1],
    /// When the access token ends (ISO 8601).
    pub expires_at: String,
    /// Seconds until then.
    pub expires_in: i64,
    /// Session the tokens belong to.
    pub session_id: String,
    /// Token that renews the access token, once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// When the session ends whatever is renewed (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_expires_at: Option<String>,
}

/// The session a valid access token belongs to. Who owns it is still to be checked with [`Self::accepts`].
#[derive(Debug, Clone, db::FromRow)]
pub struct FoundSession {
    /// Session id.
    pub id: String,
    /// Account id of the owner.
    pub owner_id: String,
    /// Name it was given.
    pub name: Option<String>,
    abilities: Option<String>,
    owner_mark: String,
    last_used: Option<i64>,
}

impl FoundSession {
    /// Whether the token was issued to `owner` with the password it has now.
    ///
    /// # Errors
    ///
    /// The application has no valid `APP_KEY`.
    pub fn accepts(&self, owner: &ApiOwner) -> laravel::Result<bool> {
        Ok(self.owner_id == owner.id && owner.made(&self.owner_mark)?)
    }

    /// What the token was issued for. Something unreadable is nothing.
    pub fn abilities(&self) -> Vec<String> {
        abilities_of(self.abilities.as_deref())
    }
}

/// The abilities in the stored text `stored`.
fn abilities_of(stored: Option<&str>) -> Vec<String> {
    stored
        .and_then(|stored| serde_json::from_str(stored).ok())
        .unwrap_or_default()
}

/// A session of whoever's account, for an administrator who watches over them: no part of a token.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
#[derive(Debug, Clone, Serialize)]
pub struct OwnedSession {
    /// Session id.
    pub id: String,
    /// Name it was given.
    pub name: Option<String>,
    /// Account id of the owner.
    pub owner_id: String,
    /// Name of the owner.
    pub owner_name: String,
    /// What it may do.
    pub abilities: Vec<String>,
    /// When it was made.
    pub created_at: Option<String>,
    /// When it was last used.
    pub last_used_at: Option<String>,
    /// When it ends.
    pub expires_at: Option<String>,
    /// Whether it ended.
    pub expired: bool,
}

/// A session as its owner sees it: no part of a token.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
#[derive(Debug, Clone, Serialize)]
pub struct SessionView {
    /// Session id.
    pub id: String,
    /// Name of the application or device.
    pub name: Option<String>,
    /// Address it signed in from.
    pub ip: Option<String>,
    /// When it signed in.
    pub created_at: Option<String>,
    /// When it was last used.
    pub last_used_at: Option<String>,
    /// Whether it can renew its access token.
    pub refreshable: bool,
    /// When it ends whatever is renewed.
    pub refresh_expires_at: Option<String>,
    /// Whether it is the session asking.
    pub current: bool,
}

#[derive(Debug, db::FromRow)]
struct SessionRow {
    id: String,
    name: Option<String>,
    ip: Option<String>,
    owner_mark: String,
    created: Option<i64>,
    last_used: Option<i64>,
    refreshable: i16,
    refresh_ends: Option<i64>,
}

#[derive(Debug, db::FromRow)]
struct RefreshRow {
    id: i64,
    session_id: String,
    owner_id: String,
    owner_mark: String,
    ends: Option<i64>,
    used: Option<i64>,
}

/// `second` (Unix time) as the API writes times, in UTC.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub fn iso_time(second: i64) -> Option<String> {
    let time = Timestamp::from_second(second).ok()?;
    Some(time.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string())
}

/// Now, in seconds.
fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

/// SHA-256 of `token`. No salt or slow hash: the token is random, not a password somebody chose.
fn hash(token: &str) -> String {
    sha256_hex(token.as_bytes())
}

/// `text` cut to `max` characters; `None` when nothing is left.
fn cut(text: &str, max: usize) -> Option<String> {
    let text: String = text.trim().chars().filter(|c| !c.is_control()).take(max).collect();
    (!text.is_empty()).then_some(text)
}

/// Most live sessions an account keeps; the one unused the longest ends when one more is opened.
const SESSIONS_MAX: i64 = 50;
/// Times an hour one session is renewed. WHY not fewer tokens remembered: an exchanged one that is forgotten would no longer tell that
/// it was stolen.
const RENEWALS_PER_HOUR: i64 = 30;

/// Opens a session for `owner` and issues its tokens.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
pub async fn open(owner: &ApiOwner, client: &ApiClient, life: TokenLife) -> laravel::Result<IssuedTokens> {
    let issued = open_for(owner, client, life, &[owner.audience.as_str().to_owned()]).await?;
    end_oldest(owner).await?;
    Ok(issued)
}

/// Signs the live sessions of `owner` out that are more than an account keeps, those unused the longest first.
async fn end_oldest(owner: &ApiOwner) -> laravel::Result<u64> {
    let (audience, account, owner_id, now) = (
        owner.audience.as_str(),
        owner.audience.account(),
        owner.id.as_str(),
        now(),
    );
    let mark = owner.mark()?;
    db::query!(
        "UPDATE gp247_api_session SET revoked_at = to_timestamp({now}) AT TIME ZONE 'UTC',
                updated_at = to_timestamp({now}) AT TIME ZONE 'UTC'
         WHERE id IN (SELECT s.id FROM gp247_api_session s
                      JOIN gp247_api_access_token a ON a.id = s.access_token_id
                      WHERE s.tokenable_type = {account} AND s.tokenable_id = {owner_id} AND s.audience = {audience}
                        AND s.revoked_at IS NULL AND a.owner_mark = {mark}
                        AND COALESCE(s.refresh_expires_at, a.expires_at) > to_timestamp({now}) AT TIME ZONE 'UTC'
                      ORDER BY COALESCE(s.last_used_at, s.created_at) DESC, s.id DESC OFFSET {SESSIONS_MAX})"
    )
    .update()
    .await
}

/// Opens a session like [`open`] whose token may do only what `abilities` name.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
pub async fn open_for(
    owner: &ApiOwner,
    client: &ApiClient,
    life: TokenLife,
    abilities: &[String],
) -> laravel::Result<IssuedTokens> {
    let id = laravel::str::uuid7().to_string();
    let (audience, account, owner_id) = (owner.audience.as_str(), owner.audience.account(), owner.id.as_str());
    let user_agent = cut(&client.user_agent, USER_AGENT_MAX);
    let name = client
        .name
        .as_deref()
        .and_then(|name| cut(name, NAME_MAX))
        .or_else(|| cut(&client.user_agent, NAME_MAX));
    let ip = cut(&client.ip, IP_MAX);
    let started = now();
    let session_ends = life.refresh.map(|seconds| started + seconds);
    let refreshable = i16::from(session_ends.is_some());
    let abilities = serde_json::to_string(abilities)?;
    db::transaction(async |_| {
        let id = id.as_str();
        db::query!(
            "INSERT INTO gp247_api_session (id, tokenable_type, tokenable_id, audience, name, ip, user_agent, abilities,
                                            refreshable, refresh_expires_at, created_at, updated_at)
             VALUES ({id}, {account}, {owner_id}, {audience}, {name}, {ip}, {user_agent}, {abilities}, {refreshable},
                     to_timestamp({session_ends}) AT TIME ZONE 'UTC', to_timestamp({started}) AT TIME ZONE 'UTC',
                     to_timestamp({started}) AT TIME ZONE 'UTC')"
        )
        .insert()
        .await?;
        issue(id, owner, started, life.access, session_ends).await
    })
    .await
}

/// Issues the tokens of session `id`, which from now on answers to them alone. Runs in the caller's transaction.
async fn issue(
    id: &str,
    owner: &ApiOwner,
    started: i64,
    access_life: i64,
    session_ends: Option<i64>,
) -> laravel::Result<IssuedTokens> {
    let access_token = format!("{ACCESS_PREFIX}{}", laravel::str::random(RANDOM_LENGTH));
    let (token_hash, mark) = (hash(&access_token), owner.mark()?);
    // WHY not past the session: renewing must not carry a session beyond the end it was given at the sign-in.
    let ends = session_ends.map_or(started + access_life, |end| end.min(started + access_life));
    let token_id = db::query!(
        "INSERT INTO gp247_api_access_token (session_id, token_hash, owner_mark, expires_at, created_at)
         VALUES ({id}, {token_hash}, {mark}, to_timestamp({ends}) AT TIME ZONE 'UTC',
                 to_timestamp({started}) AT TIME ZONE 'UTC') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::Error::msg("the access token was not stored"))?;
    db::query!("UPDATE gp247_api_session SET access_token_id = {token_id} WHERE id = {id}")
        .update()
        .await?;
    db::query!("DELETE FROM gp247_api_access_token WHERE session_id = {id} AND id <> {token_id}")
        .delete()
        .await?;
    let refresh_token = match session_ends {
        None => None,
        Some(session_ends) => {
            let token = format!("{REFRESH_PREFIX}{}", laravel::str::random(RANDOM_LENGTH));
            let token_hash = hash(&token);
            db::query!(
                "INSERT INTO gp247_api_refresh_token (session_id, token_hash, expires_at, created_at)
                 VALUES ({id}, {token_hash}, to_timestamp({session_ends}) AT TIME ZONE 'UTC',
                         to_timestamp({started}) AT TIME ZONE 'UTC')"
            )
            .insert()
            .await?;
            Some(token)
        }
    };
    Ok(IssuedTokens {
        access_token,
        token_type: "Bearer",
        scopes: [owner.audience.as_str()],
        expires_at: iso_time(ends).unwrap_or_default(),
        expires_in: (ends - started).max(0),
        session_id: id.to_owned(),
        refresh_token,
        refresh_expires_at: session_ends.and_then(iso_time),
    })
}

/// The live session `token` opens for `audience`; `None` for an unknown, expired or signed-out token, or one of another
/// audience.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
pub async fn find(audience: ApiAudience, token: &str) -> laravel::Result<Option<FoundSession>> {
    if !token.starts_with(ACCESS_PREFIX) {
        return Ok(None);
    }
    let (token_hash, audience, now) = (hash(token), audience.as_str(), now());
    let found = db::query!(
        "SELECT s.id, s.tokenable_id AS owner_id, s.name, s.abilities, a.owner_mark,
                extract(epoch FROM s.last_used_at)::bigint AS last_used
         FROM gp247_api_access_token a
         JOIN gp247_api_session s ON s.id = a.session_id AND s.access_token_id = a.id
         WHERE a.token_hash = {token_hash} AND s.audience = {audience} AND s.revoked_at IS NULL
           AND a.expires_at > to_timestamp({now}) AT TIME ZONE 'UTC'"
    )
    // WHY: a copy of the database that lags behind would refuse a new token and accept one just signed out.
    .use_write_connection()
    .select_one_as::<FoundSession>()
    .await?;
    Ok(found)
}

/// Notes that `session` is in use, at most once a minute. A failure is reported and nothing else.
pub async fn touch(session: &FoundSession) {
    let now = now();
    if session.last_used.is_some_and(|last| now - last < TOUCH_SECONDS) {
        return;
    }
    let id = session.id.as_str();
    let noted = db::query!(
        "UPDATE gp247_api_session SET last_used_at = to_timestamp({now}) AT TIME ZONE 'UTC' WHERE id = {id}"
    )
    .update()
    .await;
    if let Err(error) = noted {
        laravel::report(error);
    }
}

/// Exchanges refresh `token` for new tokens of the same session. `load` gives the account behind an id, or `None` when it may
/// not sign in; the token is then not used up.
///
/// A token exchanged before signs its session out, because two holders of one token means one of them stole it — except within
/// [`REPEAT_SECONDS`], when it is an application repeating a request whose answer it never got.
///
/// # Errors
///
/// Outer: database failures, no valid `APP_KEY`. Inner: why the token was refused.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-refresh-token-rotation
pub async fn refresh(
    audience: ApiAudience,
    token: &str,
    access_life: i64,
    load: impl AsyncFn(&str) -> laravel::Result<Option<ApiOwner>>,
) -> laravel::Result<Result<IssuedTokens, ApiFailure>> {
    let (token_hash, wanted) = (hash(token), audience.as_str());
    db::transaction(async |_| {
        // WHY locked before anything is read: two requests with one token are then answered one after the other, and the
        // second one reads what the first one wrote.
        db::query!(
            "SELECT id FROM gp247_api_session
             WHERE id = (SELECT session_id FROM gp247_api_refresh_token WHERE token_hash = {token_hash}) FOR UPDATE"
        )
        .scalar::<String>()
        .await?;
        let found = db::query!(
            "SELECT r.id, r.session_id, s.tokenable_id AS owner_id, a.owner_mark,
                    extract(epoch FROM r.expires_at)::bigint AS ends, extract(epoch FROM r.used_at)::bigint AS used
             FROM gp247_api_refresh_token r
             JOIN gp247_api_session s ON s.id = r.session_id
             JOIN gp247_api_access_token a ON a.id = s.access_token_id
             WHERE r.token_hash = {token_hash} AND s.audience = {wanted} AND s.revoked_at IS NULL"
        )
        .select_one_as::<RefreshRow>()
        .await?;
        let now = now();
        let Some(row) = found.filter(|row| row.ends.is_some_and(|end| end > now)) else {
            return Ok(Err(ApiFailure::REFRESH_INVALID));
        };
        if let Some(used) = row.used {
            if now - used <= REPEAT_SECONDS {
                return Ok(Err(ApiFailure::REFRESH_IN_PROGRESS));
            }
            tracing::warn!(session = %row.session_id, audience = wanted, "refresh token used twice; session signed out");
            end(&row.session_id, now).await?;
            return Ok(Err(ApiFailure::REFRESH_REUSED));
        }
        let Some(owner) = load(&row.owner_id).await? else {
            return Ok(Err(ApiFailure::UNAUTHENTICATED));
        };
        if !owner.made(&row.owner_mark)? {
            return Ok(Err(ApiFailure::REFRESH_INVALID));
        }
        let (id, session) = (row.id, row.session_id.as_str());
        let lately = db::query!(
            "SELECT count(*) FROM gp247_api_refresh_token
             WHERE session_id = {session} AND used_at > to_timestamp({now}) AT TIME ZONE 'UTC' - interval '1 hour'"
        )
        .scalar::<i64>()
        .await?;
        if lately.unwrap_or_default() >= RENEWALS_PER_HOUR {
            return Ok(Err(ApiFailure::RENEWED_TOO_OFTEN));
        }
        db::query!(
            "UPDATE gp247_api_refresh_token SET used_at = to_timestamp({now}) AT TIME ZONE 'UTC' WHERE id = {id}"
        )
        .update()
        .await?;
        issue(&row.session_id, &owner, now, access_life, row.ends).await.map(Ok)
    })
    .await
}

/// Signs session `id` out.
async fn end(id: &str, now: i64) -> laravel::Result<u64> {
    db::query!(
        "UPDATE gp247_api_session SET revoked_at = to_timestamp({now}) AT TIME ZONE 'UTC',
                updated_at = to_timestamp({now}) AT TIME ZONE 'UTC'
         WHERE id = {id} AND revoked_at IS NULL"
    )
    .update()
    .await
}

/// Signs session `id` out when it is one of `owner_id`'s; `false` when there is none, or its time is up already.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
pub async fn revoke(audience: ApiAudience, owner_id: &str, id: &str) -> laravel::Result<bool> {
    let (audience, now) = (audience.as_str(), now());
    let ended = db::query!(
        "UPDATE gp247_api_session SET revoked_at = to_timestamp({now}) AT TIME ZONE 'UTC',
                updated_at = to_timestamp({now}) AT TIME ZONE 'UTC'
         WHERE id = {id} AND audience = {audience} AND tokenable_id = {owner_id} AND revoked_at IS NULL
           AND COALESCE(refresh_expires_at, (SELECT a.expires_at FROM gp247_api_access_token a WHERE a.id = access_token_id))
               > to_timestamp({now}) AT TIME ZONE 'UTC'"
    )
    .update()
    .await?;
    Ok(ended > 0)
}

/// Holds session `id` of `owner_id` until the transaction of the caller ends, so its tokens are not renewed meanwhile;
/// `false` when it is signed out.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-profile
pub async fn lock(audience: ApiAudience, owner_id: &str, id: &str) -> laravel::Result<bool> {
    let audience = audience.as_str();
    let held = db::query!(
        "SELECT id FROM gp247_api_session
         WHERE id = {id} AND audience = {audience} AND tokenable_id = {owner_id} AND revoked_at IS NULL FOR UPDATE"
    )
    .scalar::<String>()
    .await?;
    Ok(held.is_some())
}

/// Lets session `id` of `owner` go on after its owner chose a new password; `owner` has the new one. Runs in the
/// transaction that writes the password.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-customer-profile
pub async fn keep(owner: &ApiOwner, id: &str) -> laravel::Result<()> {
    let (audience, owner_id, mark) = (owner.audience.as_str(), owner.id.as_str(), owner.mark()?);
    db::query!(
        "UPDATE gp247_api_access_token SET owner_mark = {mark}
         WHERE session_id = (SELECT s.id FROM gp247_api_session s
                             WHERE s.id = {id} AND s.audience = {audience} AND s.tokenable_id = {owner_id})"
    )
    .update()
    .await?;
    Ok(())
}

/// The live sessions of `owner`, newest first; `current` is the one asking.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-session-management
pub async fn list(owner: &ApiOwner, current: &str) -> laravel::Result<Vec<SessionView>> {
    let (audience, account, owner_id, now) = (
        owner.audience.as_str(),
        owner.audience.account(),
        owner.id.as_str(),
        now(),
    );
    let rows = db::query!(
        "SELECT s.id, s.name, s.ip, a.owner_mark, s.refreshable,
                extract(epoch FROM s.created_at)::bigint AS created,
                extract(epoch FROM s.last_used_at)::bigint AS last_used,
                extract(epoch FROM s.refresh_expires_at)::bigint AS refresh_ends
         FROM gp247_api_session s
         JOIN gp247_api_access_token a ON a.id = s.access_token_id
         WHERE s.tokenable_type = {account} AND s.tokenable_id = {owner_id} AND s.audience = {audience} AND s.revoked_at IS NULL
           AND COALESCE(s.refresh_expires_at, a.expires_at) > to_timestamp({now}) AT TIME ZONE 'UTC'
         ORDER BY s.created_at DESC, s.id DESC"
    )
    .select_as::<SessionRow>()
    .await?;
    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        // WHY checked here too: a session ended by a new password is over, though nobody signed it out.
        if owner.made(&row.owner_mark)? {
            sessions.push(SessionView {
                current: row.id == current,
                id: row.id,
                name: row.name,
                ip: row.ip,
                created_at: row.created.and_then(iso_time),
                last_used_at: row.last_used.and_then(iso_time),
                refreshable: row.refreshable != 0,
                refresh_expires_at: row.refresh_ends.and_then(iso_time),
            });
        }
    }
    Ok(sessions)
}

/// The sessions of administrators for `audience`, newest first: those of `owner_id`, or of everyone. One that ran out stays on
/// the list until it is removed; one ended by a new password is over and not shown.
///
/// # Errors
///
/// Database failures; no valid `APP_KEY`.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
pub async fn of_administrators(audience: ApiAudience, owner_id: Option<&str>) -> laravel::Result<Vec<OwnedSession>> {
    #[derive(db::FromRow)]
    struct Row {
        id: String,
        name: Option<String>,
        owner_id: String,
        owner_name: String,
        password: String,
        abilities: Option<String>,
        owner_mark: String,
        created: Option<i64>,
        last_used: Option<i64>,
        ends: Option<i64>,
    }
    let (stored, now) = (audience.as_str(), now());
    let rows = db::query!(
        "SELECT s.id, s.name, u.id AS owner_id, u.name AS owner_name, u.password, s.abilities, a.owner_mark,
                extract(epoch FROM s.created_at)::bigint AS created,
                extract(epoch FROM s.last_used_at)::bigint AS last_used,
                extract(epoch FROM a.expires_at)::bigint AS ends
         FROM gp247_api_session s
         JOIN gp247_api_access_token a ON a.id = s.access_token_id
         JOIN gp247_admin_user u ON u.id = s.tokenable_id
         WHERE s.audience = {stored} AND s.revoked_at IS NULL AND ({owner_id}::text IS NULL OR s.tokenable_id = {owner_id}::text)
         ORDER BY s.created_at DESC, s.id DESC"
    )
    .select_as::<Row>()
    .await?;
    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        let owner = ApiOwner {
            audience,
            id: row.owner_id,
            password_hash: row.password,
        };
        if owner.made(&row.owner_mark)? {
            sessions.push(OwnedSession {
                id: row.id,
                name: row.name,
                owner_id: owner.id,
                owner_name: row.owner_name,
                abilities: abilities_of(row.abilities.as_deref()),
                created_at: row.created.and_then(iso_time),
                last_used_at: row.last_used.and_then(iso_time),
                expires_at: row.ends.and_then(iso_time),
                expired: row.ends.is_none_or(|ends| ends <= now),
            });
        }
    }
    Ok(sessions)
}

/// Removes the sessions that ended more than a week ago, with their tokens; returns how many. They hold nothing but the
/// sign-in itself.
///
/// # Errors
///
/// Database failures; the batches already removed stay removed.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
pub async fn prune() -> laravel::Result<u64> {
    let before = now() - KEEP_DAYS * 24 * 60 * 60;
    let mut removed = 0;
    loop {
        let batch: u64 = db::transaction(async |_| {
            let ids = db::query!(
                "SELECT s.id FROM gp247_api_session s
                 LEFT JOIN gp247_api_access_token a ON a.id = s.access_token_id
                 WHERE COALESCE(s.revoked_at, s.refresh_expires_at, a.expires_at, s.created_at)
                       < to_timestamp({before}) AT TIME ZONE 'UTC'
                 ORDER BY s.id LIMIT {PRUNE_BATCH}"
            )
            .select_as::<String>()
            .await?;
            if ids.is_empty() {
                return Ok(0);
            }
            let (of_access, of_refresh, of_session) = (ids.clone(), ids.clone(), ids);
            db::query!("DELETE FROM gp247_api_access_token WHERE session_id IN ({...of_access})")
                .delete()
                .await?;
            db::query!("DELETE FROM gp247_api_refresh_token WHERE session_id IN ({...of_refresh})")
                .delete()
                .await?;
            db::query!("DELETE FROM gp247_api_session WHERE id IN ({...of_session})")
                .delete()
                .await
        })
        .await?;
        removed += batch;
        if batch < PRUNE_BATCH.unsigned_abs() {
            return Ok(removed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_in_utc() {
        assert_eq!(iso_time(0).as_deref(), Some("1970-01-01T00:00:00+00:00"));
        assert_eq!(iso_time(1_798_675_200).as_deref(), Some("2026-12-31T00:00:00+00:00"));
    }

    #[test]
    fn names_are_cut_to_their_column_and_lose_control_characters() {
        assert_eq!(cut("  My\u{7}phone \n", 100).as_deref(), Some("Myphone"));
        assert_eq!(cut("ありがとう", 3).as_deref(), Some("ありが"));
        assert_eq!(cut(" \t ", 10), None);
    }
}
