//! Reading the fields of a write, and the store of the record it is about.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-order-status

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::kernel::StoreId;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value};

use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::records::store_of;

/// Longest id of a record.
const ID_MAX: usize = 36;
/// What the history says of a change made through the API.
pub const SOURCE: &str = "API";

/// The refusal of field `name`.
pub fn wrong(name: impl Into<String>, message: &str) -> laravel::Error {
    let mut invalid = InvalidInput::new();
    invalid.add(name.into(), message);
    invalid.into()
}

/// The whole number `name` of `sent`; `None` when it was not sent.
///
/// # Errors
///
/// `422` for anything else.
pub fn whole(sent: &Map<String, Value>, name: &str) -> laravel::Result<Option<i32>> {
    let number = match sent.get(name) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Number(number)) => number.as_i64(),
        Some(Value::String(text)) => text.trim().parse().ok(),
        Some(_) => None,
    };
    number
        .and_then(|number| i32::try_from(number).ok())
        .map(Some)
        .ok_or_else(|| wrong(name, "This field must be a whole number."))
}

/// The number `name` of `sent`, exactly as sent; `None` when it was not sent.
///
/// # Errors
///
/// `422` for anything else.
pub fn amount(sent: &Map<String, Value>, name: &str) -> laravel::Result<Option<Decimal>> {
    let text = match sent.get(name) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(_) => String::new(),
    };
    text.parse()
        .map(Some)
        .map_err(|_| wrong(name, "This field must be a number."))
}

/// The text `name` of `sent`, of at most `most` characters; `None` when it was not sent or is blank.
///
/// # Errors
///
/// `422` for anything else.
pub fn text(sent: &Map<String, Value>, name: &str, most: usize) -> laravel::Result<Option<String>> {
    match sent.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.chars().count() > most => {
            Err(wrong(name, &format!("This field has at most {most} characters.")))
        }
        // WHY: PostgreSQL refuses a text with this character.
        Some(Value::String(text)) if text.contains('\0') => Err(wrong(name, "This field cannot be read.")),
        Some(Value::String(text)) => Ok(Some(text.trim().to_owned()).filter(|text| !text.is_empty())),
        Some(_) => Err(wrong(name, "This field must be a text.")),
    }
}

/// The administrator who writes, and what they may reach.
#[derive(Clone)]
pub struct Writer {
    /// Their account.
    pub user: AdminUser,
    /// The store they work on.
    pub scope: AdminStore,
}

impl Writer {
    /// Who sent `request`, on a route behind the permission of a screen.
    ///
    /// # Errors
    ///
    /// `401`; a route without a store bound.
    ///
    /// AI-DLC: unit api-admin-write · story US-api-admin-write-order-status
    pub fn of(user: AdminUser, request: &Request) -> laravel::Result<Self> {
        let scope = request
            .extension::<AdminStore>()
            .cloned()
            .ok_or_else(|| laravel::Error::msg("a writing route of administrators has no store bound"))?;
        Ok(Self { user, scope })
    }

    /// The context of a write on record `id` of `table`, in the record's own store.
    ///
    /// # Errors
    ///
    /// `404` for a record that is not there or belongs to a store the administrator does not work on; database failures.
    ///
    /// AI-DLC: unit api-admin-write · story US-api-admin-write-order-status
    pub async fn on(&self, table: &'static str, id: &str) -> laravel::Result<WriteContext> {
        let not_found = || ApiFailure::NOT_FOUND.into_error();
        if id.is_empty() || id.len() > ID_MAX || id.contains('\0') {
            return Err(not_found());
        }
        let store = store_of(table, id).await?.ok_or_else(not_found)?;
        let store = StoreId::parse(&store)?;
        if self.scope.record_filter().is_some_and(|only| *only != store) {
            return Err(not_found());
        }
        Ok(WriteContext::admin(store, self.user.id.clone(), self.scope.is_root()).through(SOURCE))
    }
}
