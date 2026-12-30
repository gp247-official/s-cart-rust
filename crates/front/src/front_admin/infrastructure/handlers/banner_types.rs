//! Banner types screen (`front::banner_type/Index`, US-FADM-001): the list beside a panel to add a row or edit the open one.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-store-content-assignment

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use laravel::inertia::Page;
use laravel::prelude::*;

use super::code_screen::{self, CodeForm};
use super::common::{ContentDeletion, ContentListQuery};
use crate::front_admin::application::code_groups::BANNER_TYPES;

/// Inertia page of the screen.
const PAGE: &str = "front::banner_type/Index";

/// The screen: a page of rows and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub async fn index(Query(params): Query<ContentListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    code_screen::index(&BANNER_TYPES, PAGE, &params, &scope).await
}

/// Adds a row of the administrator's store.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub async fn store(scope: AdminStore, Valid(form): Valid<CodeForm>) -> laravel::Result<Redirect> {
    code_screen::store(&BANNER_TYPES, &route!(index)?, &scope, &form).await
}

/// Saves row `id`.
///
/// # Errors
///
/// `404` outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(
    Params(id): Params<String>,
    scope: AdminStore,
    Valid(form): Valid<CodeForm>,
) -> laravel::Result<Redirect> {
    code_screen::update(&BANNER_TYPES, &route!(index)?, &id, &scope, &form).await
}

/// Deletes the selected rows.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub async fn destroy(scope: AdminStore, Valid(form): Valid<ContentDeletion>) -> laravel::Result<Redirect> {
    code_screen::destroy(&BANNER_TYPES, &route!(index)?, &scope, &form).await
}
