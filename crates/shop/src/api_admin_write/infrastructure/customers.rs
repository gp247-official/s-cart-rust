//! `PATCH /api/v2/core/customer/{id}`: a customer is locked or unlocked, as a CRM decides. Everything else about them is theirs, or for the
//! admin screen.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-customer-status

use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::api_sync::infrastructure::writing::{Key, only, sent, write_once};
use gp247_core::compat_foundation::infrastructure::api::handlers::reading::detail;
use laravel::http::Response;
use laravel::prelude::*;

use super::fields::{Writer, whole, wrong};
use crate::compat_foundation::infrastructure::api::Customers;
use crate::shop_admin::application::customer::set_status;

/// Table of the customers.
const TABLE: &str = "gp247_shop_customer";

/// `PATCH /customer/{id}`: `status` 0 locks the account at once, on the site and in every application; 1 unlocks it.
///
/// # Errors
///
/// `404`, field errors, those of [`write_once`]; database failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-customer-status
pub async fn update(
    Authenticated(user): Authenticated<AdminUser>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let (sent, writer) = (sent(&request)?, Writer::of(user, &request)?);
    write_once(&request, Key::Optional, &sent, || {
        Box::pin(async {
            let context = writer.on(TABLE, &id).await?;
            only(&sent, &["status"])?;
            let active = match whole(&sent, "status")? {
                Some(0) => false,
                Some(1) => true,
                _ => return Err(wrong("status", "The status is 0 or 1.")),
            };
            set_status(&context, &id, active).await?;
            detail::<Customers, true>(&request, &id).await
        })
    })
    .await
}
