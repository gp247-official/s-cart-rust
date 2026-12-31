//! The customer as signing in needs them: credentials, lock, language of nothing else. Reads only; every write of the
//! password goes through `shop_admin::application::customer::change_password`.
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-adr ADR-storefront-customer-session-guard

use laravel::auth::Authenticatable;
use laravel::db;
use laravel::hash::PasswordHash;

/// `status` of a customer who may sign in (S-Cart PHP: 1 active, 0 locked).
pub const ACTIVE_STATUS: i16 = 1;

/// A customer who signs in with their e-mail address.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
#[derive(Clone)]
pub struct CustomerAccount {
    /// Id (`CUS-…`).
    pub id: String,
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: Option<String>,
    /// E-mail address.
    pub email: Option<String>,
    /// Password hash; a customer an administrator created without one cannot sign in.
    pub password: Option<PasswordHash>,
    /// `1` active, anything else locked.
    pub status: i16,
    /// Store the customer belongs to.
    pub store_id: String,
    /// Token of "remember me" cookies.
    pub remember_token: Option<String>,
    /// The e-mail address was confirmed.
    pub verified: bool,
}

impl std::fmt::Debug for CustomerAccount {
    /// Names the customer by id only: a log line must never carry personal data or a hash.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CustomerAccount")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl CustomerAccount {
    /// Whether the customer may sign in.
    pub fn is_active(&self) -> bool {
        self.status == ACTIVE_STATUS
    }

    /// Full name as the pages show it.
    pub fn name(&self) -> String {
        format!("{} {}", self.first_name, self.last_name.as_deref().unwrap_or_default())
            .trim()
            .to_string()
    }
}

impl Authenticatable for CustomerAccount {
    type Id = String;

    fn auth_id(&self) -> String {
        self.id.clone()
    }

    fn auth_password(&self) -> Option<&PasswordHash> {
        self.password.as_ref()
    }

    fn remember_token(&self) -> Option<&str> {
        self.remember_token.as_deref()
    }
}

/// Row of [`CustomerAccount`].
#[derive(db::FromRow)]
struct Row {
    id: String,
    first_name: String,
    last_name: Option<String>,
    email: Option<String>,
    password: Option<String>,
    status: i16,
    store_id: String,
    remember_token: Option<String>,
    verified: bool,
}

impl From<Row> for CustomerAccount {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            first_name: row.first_name,
            last_name: row.last_name,
            email: row.email.filter(|email| !email.trim().is_empty()),
            password: row
                .password
                .filter(|hash| !hash.is_empty())
                .map(|hash| PasswordHash::from(hash.as_str())),
            status: row.status,
            store_id: row.store_id,
            remember_token: row.remember_token.filter(|token| !token.is_empty()),
            verified: row.verified,
        }
    }
}

/// Customer `id` as stored now.
///
/// # Errors
///
/// Database failures.
pub async fn find_account(id: &str) -> laravel::Result<Option<CustomerAccount>> {
    Ok(db::query!(
        "SELECT id, first_name, last_name, email, password, COALESCE(status, 0)::smallint AS status,
                COALESCE(store_id, '1') AS store_id, remember_token, (email_verified_at IS NOT NULL) AS verified
         FROM gp247_shop_customer WHERE id = {id}::text"
    )
    // WHY: a copy of the database that lags behind would still let in a customer just locked.
    .use_write_connection()
    .select_as::<Row>()
    .await?
    .into_iter()
    .next()
    .map(CustomerAccount::from))
}

/// The customer whose address is `email`, in any letter case (addresses are unique across the stores of the site).
///
/// # Errors
///
/// Database failures.
pub async fn find_by_email(email: &str) -> laravel::Result<Option<CustomerAccount>> {
    let email = email.trim();
    if email.is_empty() {
        // WHY: customers without an address must never be found by a blank one.
        return Ok(None);
    }
    Ok(db::query!(
        "SELECT id, first_name, last_name, email, password, COALESCE(status, 0)::smallint AS status,
                COALESCE(store_id, '1') AS store_id, remember_token, (email_verified_at IS NOT NULL) AS verified
         FROM gp247_shop_customer WHERE lower(email) = lower({email}::text) LIMIT 1"
    )
    .select_as::<Row>()
    .await?
    .into_iter()
    .next()
    .map(CustomerAccount::from))
}
