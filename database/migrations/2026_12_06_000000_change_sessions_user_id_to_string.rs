//! Stores the signed-in user id of a session as a string.
//!
//! WHY: the skeleton migration creates `sessions.user_id` as `bigint`, but GP247 administrators have string ids
//! (`AU-…`), so the database session driver could not save a signed-in session on PostgreSQL. Widening to a string
//! keeps every existing value (a number converts to its text form) and the index on the column; it loses no data.
//! Forward-only, like every migration of this app.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-adr ADR-admin-shell-admin-authentication

use laravel::db::Transaction;

/// Changes `sessions.user_id` from `bigint` to a nullable string.
///
/// # Errors
///
/// Returns the database error when the column cannot be altered.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("sessions", |table| {
            // WHY: `.change()` replaces the whole definition, so `nullable()` must be repeated; the existing index
            // is kept by PostgreSQL across the type change and is not redeclared.
            table.string("user_id").nullable().change();
        })
        .await
}
