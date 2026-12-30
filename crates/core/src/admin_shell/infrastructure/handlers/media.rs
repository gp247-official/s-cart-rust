//! Media library (`core::media/Index`, paths `uploads…` as in S-Cart PHP): the screen, and the JSON requests its browser
//! makes, which are the same inside the picker of every form. The browser names a category, a store and folders below
//! them — never a path; the server settles the store and builds the path.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-story US-admin-lfm-working-dir
// @aidlc-story US-UI-004
// @aidlc-adr ADR-admin-shell-media-manager

use laravel::http::{StatusCode, UploadedFile};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::{Value, json};

use crate::admin_shell::application::media_library::{
    MediaFile, create_folder, delete_file, delete_folder, listing, rename_file, store_upload, target_store,
};
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::application::translator::translator;
use crate::admin_shell::domain::media_library::{
    MAX_FILE_KB, MAX_IMAGE_PIXELS, MAX_IMAGE_SIDE, MediaCategory, MediaFolder, MediaRefusal,
};
use crate::admin_shell::infrastructure::media_jobs::MakeThumbnail;

/// Where the browser is, from the query string.
#[laravel::query]
pub struct MediaListQuery {
    #[default]
    category: String,
    store: Option<String>,
    #[default]
    folder: String,
    #[default]
    q: String,
    page: Option<usize>,
}

/// A file being uploaded.
#[laravel::input]
#[validate(authenticated)]
pub struct MediaUpload {
    #[validate(required, max_length(30))]
    category: String,
    #[serde(default)]
    #[validate(max_length(40))]
    store: Option<String>,
    #[serde(default)]
    #[validate(max_length(255))]
    folder: Option<String>,
    #[validate(required, max_kilobytes(25600))]
    file: UploadedFile,
}

/// A change to a file or a folder.
#[laravel::input]
#[validate(authenticated)]
pub struct MediaChange {
    #[validate(required, max_length(30))]
    category: String,
    #[serde(default)]
    #[validate(max_length(40))]
    store: Option<String>,
    #[serde(default)]
    #[validate(max_length(255))]
    folder: Option<String>,
    /// The file or folder changed, or the name typed for a new folder.
    #[validate(required, max_length(255))]
    name: String,
    /// New name of a file.
    #[serde(default)]
    #[validate(max_length(255))]
    new_name: Option<String>,
}

/// A category as the screen lists it.
#[derive(Debug, Serialize)]
struct CategoryView {
    key: String,
    label: String,
    accept: String,
}

impl From<&MediaCategory> for CategoryView {
    fn from(category: &MediaCategory) -> Self {
        Self {
            key: category.key.clone(),
            label: category.label.clone(),
            accept: category.accepts.accept_attribute(),
        }
    }
}

/// The category `key` of the site.
async fn category(key: &str) -> laravel::Result<MediaCategory> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    registry.media_category(key).cloned().ok_or_else(|| laravel::abort(404))
}

/// The folder a request works in. A category, a store or a folder that does not exist is not found; a folder that tries
/// to leave the tree is not found either.
async fn folder_of(
    scope: &AdminStore,
    category: &MediaCategory,
    store: Option<&str>,
    folder: &str,
) -> laravel::Result<MediaFolder> {
    let store = target_store(scope, store).await?.ok_or_else(|| laravel::abort(404))?;
    MediaFolder::new(category, &store, folder).map_err(|_| laravel::abort(404))
}

/// Answer to a refused request: `404` for what is not there, else a message on `field`.
async fn refused(refusal: MediaRefusal, field: &str) -> laravel::Result<laravel::Error> {
    let key = match refusal {
        MediaRefusal::Missing => return Ok(laravel::abort(404)),
        MediaRefusal::Type => "type",
        MediaRefusal::Unreadable => "unreadable",
        MediaRefusal::Dimensions => "dimensions",
        MediaRefusal::Name => "name",
        MediaRefusal::TooLong => "too_long",
        MediaRefusal::TooDeep => "too_deep",
        MediaRefusal::Exists => "exists",
        MediaRefusal::NotEmpty => "not_empty",
        MediaRefusal::NoRoom => "no_room",
    };
    let side = MAX_IMAGE_SIDE.to_string();
    let megapixels = (MAX_IMAGE_PIXELS / 1_000_000).to_string();
    let message = translator().await?.get(
        &format!("admin.media.refusal.{key}"),
        &[("side", &side), ("megapixels", &megapixels)],
    );
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    Ok(errors.into())
}

/// Queues the thumbnail of `file`. A queue that does not answer must not fail an upload that is already stored.
async fn queue_thumbnail(folder: &MediaFolder, file: &MediaFile) {
    if !file.image {
        return;
    }
    let job = MakeThumbnail {
        path: folder.file(&file.name),
    };
    if let Err(error) = job.dispatch().await {
        laravel::report(error);
    }
}

/// The screen.
///
/// # Errors
///
/// The registry cannot be resolved (a wiring error).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn index() -> laravel::Result<Page> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let categories: Vec<CategoryView> = registry.media_categories().iter().map(CategoryView::from).collect();
    Ok(inertia::render(
        "core::media/Index",
        props! { "categories" => categories, "maxMb" => MAX_FILE_KB / 1024 },
    ))
}

/// A page of a folder.
///
/// # Errors
///
/// `404` for a category, store or folder that does not exist; storage or database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn list(Query(query): Query<MediaListQuery>, scope: AdminStore) -> laravel::Result<Json<Value>> {
    let category = category(&query.category).await?;
    let folder = folder_of(&scope, &category, query.store.as_deref(), &query.folder).await?;
    match listing(&folder, &query.q, query.page.unwrap_or(1)).await? {
        Ok(found) => Ok(Json(json!({
            "folder": folder.below(),
            "accept": category.accepts.accept_attribute(),
            "maxMb": MAX_FILE_KB / 1024,
            "listing": found,
        }))),
        Err(refusal) => Err(refused(refusal, "folder").await?),
    }
}

/// Stores an uploaded file.
///
/// # Errors
///
/// `404` for a category, store or folder that does not exist; `422` on `file` for a file that is refused; storage or
/// database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn store(scope: AdminStore, Valid(form): Valid<MediaUpload>) -> laravel::Result<Response> {
    let category = category(&form.category).await?;
    let below = form.folder.as_deref().unwrap_or_default();
    let folder = folder_of(&scope, &category, form.store.as_deref(), below).await?;
    match store_upload(&category, &folder, &form.file).await? {
        Ok(file) => {
            queue_thumbnail(&folder, &file).await;
            Ok(created(json!({ "file": file })))
        }
        Err(refusal) => Err(refused(refusal, "file").await?),
    }
}

/// Renames a file.
///
/// # Errors
///
/// `404` when it is gone, `422` on `new_name` for a name that is refused; storage or database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn rename(scope: AdminStore, Valid(form): Valid<MediaChange>) -> laravel::Result<Json<Value>> {
    let folder = changed_folder(&scope, &form).await?;
    let wanted = form.new_name.as_deref().unwrap_or_default();
    match rename_file(&folder, &form.name, wanted).await? {
        Ok(file) => {
            queue_thumbnail(&folder, &file).await;
            Ok(Json(json!({ "file": file })))
        }
        Err(refusal) => Err(refused(refusal, "new_name").await?),
    }
}

/// Deletes a file.
///
/// # Errors
///
/// `404` when it is gone, `422` on `name`; storage or database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn destroy(scope: AdminStore, Valid(form): Valid<MediaChange>) -> laravel::Result<Json<Value>> {
    let folder = changed_folder(&scope, &form).await?;
    match delete_file(&folder, &form.name).await? {
        Ok(()) => Ok(Json(json!({ "deleted": form.name }))),
        Err(refusal) => Err(refused(refusal, "name").await?),
    }
}

/// Creates a folder.
///
/// # Errors
///
/// `404` for a parent that does not exist, `422` on `name`; storage or database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn store_folder(scope: AdminStore, Valid(form): Valid<MediaChange>) -> laravel::Result<Response> {
    let folder = changed_folder(&scope, &form).await?;
    match create_folder(&folder, &form.name).await? {
        Ok(name) => Ok(created(json!({ "folder": name }))),
        Err(refusal) => Err(refused(refusal, "name").await?),
    }
}

/// Deletes an empty folder.
///
/// # Errors
///
/// `404` when it is gone, `422` on `name` when something is left in it; storage or database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn destroy_folder(scope: AdminStore, Valid(form): Valid<MediaChange>) -> laravel::Result<Json<Value>> {
    let parent = changed_folder(&scope, &form).await?;
    let folder = parent.child(&form.name).map_err(|_| laravel::abort(404))?;
    match delete_folder(&folder).await? {
        Ok(()) => Ok(Json(json!({ "deleted": form.name }))),
        Err(refusal) => Err(refused(refusal, "name").await?),
    }
}

/// The folder a change works in.
async fn changed_folder(scope: &AdminStore, form: &MediaChange) -> laravel::Result<MediaFolder> {
    let category = category(&form.category).await?;
    folder_of(
        scope,
        &category,
        form.store.as_deref(),
        form.folder.as_deref().unwrap_or_default(),
    )
    .await
}

/// `201` with `body`.
fn created(body: Value) -> Response {
    Json(body).into_response().with_status(StatusCode::CREATED)
}
