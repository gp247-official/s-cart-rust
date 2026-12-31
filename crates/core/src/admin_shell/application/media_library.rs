//! The media library (ADR-admin-shell-media-manager): listing a folder, storing an upload, and renaming or deleting what
//! is there, on the framework's `media` disk. Callers pass a [`MediaFolder`], which only exists for the store the server
//! settled ([`target_store`]), so no path of the browser reaches the disk unchecked.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-story US-admin-lfm-working-dir
// @aidlc-adr ADR-admin-shell-media-manager
// @aidlc-adr ADR-front-admin-store-partitioned-media-paths

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use laravel::http::UploadedFile;
use laravel::storage::{self, Disk};
use laravel::stream::{StreamExt, TryStreamExt};
use laravel::{db, str};
use serde::Serialize;

use super::disk_space::has_room;
use super::media_document::office_kind;
use super::media_image;
use super::picture_metadata::{NotesStay, without_notes};
use super::store_scoped::AdminStore;
use crate::admin_shell::domain::media_library::{
    MAX_FILE_KB, MediaCategory, MediaFolder, MediaKind, MediaRefusal, THUMBS, check_dimensions, check_file_name,
    check_url, extension_of, folder_name, public_url, renamed, stored_name,
};
use crate::admin_shell::domain::media_path::MEDIA_ROOT;
use crate::kernel::StoreId;

/// Disk of the media tree (`public/data`).
pub const MEDIA_DISK: &str = "media";
/// Files shown at once.
pub const PER_PAGE: usize = 48;
/// Most files of one folder the screen looks through; a larger folder says so.
pub const MAX_ENTRIES: usize = 10_000;
/// Files whose details are read at the same time.
const READ_AHEAD: usize = 16;
/// Characters that keep a stored name from meeting another one.
const TOKEN_LEN: usize = 6;

/// A file of the library as the screen shows it.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaFile {
    /// File name.
    pub name: String,
    /// Address records store (`/data/banner/a.png`); `None` when its name must be changed before it can be used.
    pub url: Option<String>,
    /// Address of its thumbnail, once there is one.
    pub thumb: Option<String>,
    /// Whether it is a picture.
    pub image: bool,
    /// Size in bytes.
    pub size: u64,
    /// Seconds since 1970 of the last change.
    pub modified: u64,
}

/// One page of a folder.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaListing {
    /// Folders inside, by name (first page only).
    pub folders: Vec<String>,
    /// Files of the page, newest first.
    pub files: Vec<MediaFile>,
    /// Files that match.
    pub total: usize,
    /// Page shown, from 1.
    pub page: usize,
    /// Number of pages, at least 1.
    pub pages: usize,
    /// Whether the folder holds more files than the screen looks through.
    pub truncated: bool,
}

/// The media disk.
fn disk() -> laravel::Result<Disk> {
    storage::disk(MEDIA_DISK)
}

/// Store whose files the administrator works with, settled here and never taken from the browser as it is: an
/// administrator of one store always works in that store; one of the root store works in `requested` — the store of the
/// record being edited — or, without one, in the shared part.
///
/// `None` when `requested` names no store of the site.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-lfm-working-dir
pub async fn target_store(scope: &AdminStore, requested: Option<&str>) -> laravel::Result<Option<StoreId>> {
    if !scope.is_root() {
        return Ok(Some(scope.store().clone()));
    }
    let Some(requested) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(Some(StoreId::root()));
    };
    let Ok(store) = StoreId::parse(requested) else {
        return Ok(None);
    };
    if store.is_root() || store.is_global() {
        return Ok(Some(StoreId::root()));
    }
    let id = store.as_str();
    let known = db::query!("SELECT id FROM gp247_admin_store WHERE id = {id}")
        .scalar::<String>()
        .await?;
    Ok(known.map(|_| store))
}

/// The page `page` of `folder`, with only the files whose name contains `search`.
///
/// # Errors
///
/// [`MediaRefusal::Missing`] when a folder below the top one is not there; storage failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn listing(
    folder: &MediaFolder,
    search: &str,
    page: usize,
) -> laravel::Result<Result<MediaListing, MediaRefusal>> {
    let disk = disk()?;
    let path = folder.path();
    // WHY: the top folder of a category appears with its first file; until then it is simply empty.
    if !folder.is_top() && !disk.directory_exists(&path).await? {
        return Ok(Err(MediaRefusal::Missing));
    }
    let names = file_names(&disk, &path).await?;
    let truncated = names.len() > MAX_ENTRIES;
    let search = search.trim().to_lowercase();
    let matching: Vec<String> = names
        .into_iter()
        .take(MAX_ENTRIES)
        .filter(|name| search.is_empty() || name.to_lowercase().contains(&search))
        .collect();
    let mut found = with_details(&disk, folder, matching).await?;
    found.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));

    let total = found.len();
    let pages = total.div_ceil(PER_PAGE).max(1);
    let page = page.clamp(1, pages);
    let mut files: Vec<MediaFile> = found.into_iter().skip((page - 1) * PER_PAGE).take(PER_PAGE).collect();
    let thumbs: HashSet<String> = file_names(&disk, &format!("{path}/{THUMBS}"))
        .await?
        .into_iter()
        .collect();
    for file in &mut files {
        let thumb = folder.thumb(&file.name);
        if thumb.rsplit('/').next().is_some_and(|name| thumbs.contains(name)) {
            file.thumb = public_url(&thumb);
        }
    }
    let folders = if page == 1 {
        child_folders(&disk, folder, &search).await?
    } else {
        Vec::new()
    };
    Ok(Ok(MediaListing {
        folders,
        files,
        total,
        page,
        pages,
        truncated,
    }))
}

/// Stores `file` in `folder` of `category` under a new name and returns it. The type is read from the contents, never
/// from the name or from what the browser says.
///
/// # Errors
///
/// [`MediaRefusal::Type`], [`MediaRefusal::Unreadable`], [`MediaRefusal::Dimensions`], [`MediaRefusal::TooLong`], or
/// [`MediaRefusal::Missing`] for a folder that is gone, [`MediaRefusal::NoRoom`] on a disk nearly full; storage failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn store_upload(
    category: &MediaCategory,
    folder: &MediaFolder,
    file: &UploadedFile,
) -> laravel::Result<Result<MediaFile, MediaRefusal>> {
    let kind = match file.content_type() {
        // WHY only where documents may go: opening an archive is work no picture folder needs.
        Some(mime) if is_archive(mime) && category.accepts.allows(MediaKind::Docx) => {
            office_kind(file.path().to_path_buf()).await?
        }
        Some(mime) => MediaKind::of_mime(mime),
        None => None,
    };
    let Some(kind) = kind.filter(|kind| category.accepts.allows(*kind)) else {
        return Ok(Err(MediaRefusal::Type));
    };
    if !laravel::task::spawn_blocking(has_room).await? {
        return Ok(Err(MediaRefusal::NoRoom));
    }
    if kind.is_image() {
        // WHY before storing: only the header is read, so an image that would unpack into gigabytes costs nothing.
        let Some((width, height)) = media_image::dimensions(file.path().to_path_buf(), kind).await? else {
            return Ok(Err(MediaRefusal::Unreadable));
        };
        if let Err(refusal) = check_dimensions(width, height) {
            return Ok(Err(refusal));
        }
    }
    let disk = disk()?;
    if !folder.is_top() && !disk.directory_exists(&folder.path()).await? {
        return Ok(Err(MediaRefusal::Missing));
    }
    let name = stored_name(file.client_name(), &token(), kind);
    if let Err(refusal) = check_url(&format!("{MEDIA_ROOT}/{}", folder.thumb(&name))) {
        return Ok(Err(refusal));
    }
    let Ok(cleaned) = published(file.path().to_path_buf(), kind).await? else {
        return Ok(Err(MediaRefusal::Unreadable));
    };
    match cleaned {
        Some(clean) => disk.put(&format!("{}/{name}", folder.path()), clean).await?,
        None => drop(file.store_as(folder.path(), name.as_str()).disk(MEDIA_DISK).await?),
    }
    Ok(details(&disk, folder, name).await?.ok_or(MediaRefusal::Missing))
}

/// The picture at `path` without the notes of its camera (where and when it was taken); `None` when it goes out as it is.
async fn published(path: PathBuf, kind: MediaKind) -> laravel::Result<Result<Option<Vec<u8>>, NotesStay>> {
    if !kind.is_image() {
        return Ok(Ok(None));
    }
    let cleaned = laravel::task::spawn_blocking(move || {
        let bytes = std::fs::read(path)?;
        Ok::<_, std::io::Error>(without_notes(kind, &bytes))
    });
    Ok(cleaned.await??)
}

/// Creates the folder the owner typed as `typed` inside `folder` and returns its name.
///
/// # Errors
///
/// [`MediaRefusal::Name`], [`MediaRefusal::TooDeep`], [`MediaRefusal::TooLong`], [`MediaRefusal::Exists`]; storage
/// failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn create_folder(folder: &MediaFolder, typed: &str) -> laravel::Result<Result<String, MediaRefusal>> {
    let disk = disk()?;
    let (name, child) = match folder_name(typed).and_then(|name| folder.child(&name).map(|child| (name, child))) {
        Ok(named) => named,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if disk.directory_exists(&child.path()).await? {
        return Ok(Err(MediaRefusal::Exists));
    }
    disk.make_directory(&child.path()).await?;
    Ok(Ok(name))
}

/// Gives the file `name` of `folder` the new name `wanted`, keeping its extension, and returns it. Records that use the
/// old address are not changed.
///
/// # Errors
///
/// [`MediaRefusal::Name`], [`MediaRefusal::TooLong`] or [`MediaRefusal::Missing`]; storage failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn rename_file(
    folder: &MediaFolder,
    name: &str,
    wanted: &str,
) -> laravel::Result<Result<MediaFile, MediaRefusal>> {
    let extension = extension_of(name)
        .map(str::to_ascii_lowercase)
        .filter(|e| e.len() <= 8 && e.bytes().all(|b| b.is_ascii_alphanumeric()));
    let (Ok(()), Some(extension)) = (check_file_name(name), extension) else {
        return Ok(Err(MediaRefusal::Name));
    };
    if wanted.trim().is_empty() {
        return Ok(Err(MediaRefusal::Name));
    }
    let new_name = renamed(wanted, &token(), &extension);
    if let Err(refusal) = check_url(&format!("{MEDIA_ROOT}/{}", folder.thumb(&new_name))) {
        return Ok(Err(refusal));
    }
    let disk = disk()?;
    if details(&disk, folder, name.to_owned()).await?.is_none() {
        return Ok(Err(MediaRefusal::Missing));
    }
    disk.move_to(&folder.file(name), &folder.file(&new_name)).await?;
    disk.delete(&folder.thumb(name)).await?;
    Ok(details(&disk, folder, new_name).await?.ok_or(MediaRefusal::Missing))
}

/// Deletes the file `name` of `folder` with its thumbnail.
///
/// # Errors
///
/// [`MediaRefusal::Name`] or [`MediaRefusal::Missing`]; storage failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn delete_file(folder: &MediaFolder, name: &str) -> laravel::Result<Result<(), MediaRefusal>> {
    if let Err(refusal) = check_file_name(name) {
        return Ok(Err(refusal));
    }
    let disk = disk()?;
    if details(&disk, folder, name.to_owned()).await?.is_none() {
        return Ok(Err(MediaRefusal::Missing));
    }
    disk.delete(&folder.file(name)).await?;
    disk.delete(&folder.thumb(name)).await?;
    Ok(Ok(()))
}

/// Deletes `folder` when nothing of the owner is left in it (thumbnails do not count).
///
/// # Errors
///
/// [`MediaRefusal::Name`] for the top folder of a category, [`MediaRefusal::Missing`], [`MediaRefusal::NotEmpty`];
/// storage failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn delete_folder(folder: &MediaFolder) -> laravel::Result<Result<(), MediaRefusal>> {
    if folder.is_top() {
        return Ok(Err(MediaRefusal::Name));
    }
    let disk = disk()?;
    let path = folder.path();
    if !disk.directory_exists(&path).await? {
        return Ok(Err(MediaRefusal::Missing));
    }
    let files = disk.files(&path).next().await.transpose()?;
    let folders: Vec<String> = disk.directories(&path).try_collect().await?;
    if files.is_some() || folders.iter().any(|found| last_segment(found) != THUMBS) {
        return Ok(Err(MediaRefusal::NotEmpty));
    }
    disk.delete_directory(&format!("{path}/{THUMBS}")).await?;
    let Some(real) = disk.path(&path)? else {
        disk.delete_directory(&path).await?;
        return Ok(Ok(()));
    };
    // WHY not the disk's own deletion: it takes the contents along, and a file uploaded since the check would be lost.
    match laravel::task::spawn_blocking(move || std::fs::remove_dir(real)).await? {
        Ok(()) => Ok(Ok(())),
        Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => Ok(Err(MediaRefusal::NotEmpty)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Err(MediaRefusal::Missing)),
        Err(error) => Err(error.into()),
    }
}

/// Makes the thumbnail of the picture at `path` of the media disk. A picture that is gone, broken or too large to
/// unpack gets none; the screen then shows the picture itself.
///
/// # Errors
///
/// Storage failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn make_thumbnail(path: &str) -> laravel::Result<()> {
    let disk = disk()?;
    let bytes = match disk.get_with_limit(path, MAX_FILE_KB * 1024).await {
        Ok(bytes) => bytes,
        Err(error) if error.is::<storage::NotFound>() || error.is::<storage::TooLarge>() => return Ok(()),
        Err(error) => return Err(error),
    };
    let Some(thumb) = media_image::thumbnail(bytes).await? else {
        tracing::info!(path, "no thumbnail: the picture cannot be read within the limits");
        return Ok(());
    };
    let target = crate::admin_shell::domain::media_library::thumb_of(path);
    disk.put(&target, thumb).await?;
    // WHY: the file may have been renamed or deleted meanwhile, and nothing else would ever remove this thumbnail.
    if disk.missing(path).await? {
        disk.delete(&target).await?;
    }
    Ok(())
}

/// Address of the small picture made of the one at `url`; `None` when there is none, or when the picture is not in the
/// library.
///
/// # Errors
///
/// Storage failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn thumbnail_url(url: &str) -> laravel::Result<Option<String>> {
    let Some(path) = url.strip_prefix(MEDIA_ROOT).and_then(|rest| rest.strip_prefix('/')) else {
        return Ok(None);
    };
    let thumb = crate::admin_shell::domain::media_library::thumb_of(path);
    let made = !thumb.contains("..") && disk()?.exists(&thumb).await?;
    Ok(made.then(|| format!("{MEDIA_ROOT}/{thumb}")))
}

/// Whether contents of type `mime` are a zip archive, which an office file is too: the first bytes do not tell them apart
/// reliably, so the archive itself is asked.
fn is_archive(mime: &str) -> bool {
    mime == "application/zip" || mime.starts_with("application/vnd.openxmlformats-officedocument")
}

/// Random part of a stored name.
fn token() -> String {
    str::random(TOKEN_LEN).to_ascii_lowercase()
}

/// Last segment of a path.
fn last_segment(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Names of the visible files directly in `path`, at most one more than [`MAX_ENTRIES`].
async fn file_names(disk: &Disk, path: &str) -> laravel::Result<Vec<String>> {
    let names: Vec<String> = disk
        .files(path)
        .map_ok(|found| last_segment(&found).to_owned())
        .try_filter(|name| std::future::ready(!name.starts_with('.')))
        .take(MAX_ENTRIES + 1)
        .try_collect()
        .await?;
    Ok(names)
}

/// Folders of the owner directly in `folder` whose name contains `search`, by name. Store folders are left out of the
/// shared part: they belong to their store.
async fn child_folders(disk: &Disk, folder: &MediaFolder, search: &str) -> laravel::Result<Vec<String>> {
    let found: Vec<String> = disk.directories(&folder.path()).take(MAX_ENTRIES).try_collect().await?;
    let mut folders: Vec<String> = found
        .iter()
        .map(|path| last_segment(path).to_owned())
        .filter(|name| folder.child(name).is_ok() && name.to_lowercase().contains(search))
        .collect();
    folders.sort();
    Ok(folders)
}

/// Details of the files `names` of `folder`; files gone meanwhile are left out.
async fn with_details(disk: &Disk, folder: &MediaFolder, names: Vec<String>) -> laravel::Result<Vec<MediaFile>> {
    let found: Vec<Option<MediaFile>> = laravel::stream::iter(names)
        .map(|name| details(disk, folder, name))
        .buffer_unordered(READ_AHEAD)
        .try_collect()
        .await?;
    Ok(found.into_iter().flatten().collect())
}

/// The file `name` of `folder`, or `None` when it is not there (or is not a file).
async fn details(disk: &Disk, folder: &MediaFolder, name: String) -> laravel::Result<Option<MediaFile>> {
    let path = folder.file(&name);
    let metadata = match disk.metadata(&path).await {
        Ok(metadata) => metadata,
        Err(error) if error.is::<storage::NotFound>() => return Ok(None),
        Err(error) => return Err(error),
    };
    let modified = metadata
        .last_modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    Ok(Some(MediaFile {
        url: public_url(&path),
        thumb: None,
        image: MediaKind::of_name(&name).is_some_and(MediaKind::is_image),
        size: metadata.size,
        modified,
        name,
    }))
}
