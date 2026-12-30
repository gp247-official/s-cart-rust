//! Rules of the media library (ADR-admin-shell-media-manager): what a category accepts, which files are taken by their
//! contents, how a stored file and a folder are named, and where a thumbnail sits. Nothing here touches the disk; which
//! store a path belongs to is decided by [`super::media_path`].
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-story US-admin-lfm-working-dir
// @aidlc-adr ADR-admin-shell-media-manager

use crate::admin_shell::domain::media_path::{MEDIA_ROOT, MediaPathError, normalize, store_folder};
use crate::kernel::StoreId;
use crate::kernel::text::word_format_url;

/// Largest file, in kilobytes. The reverse proxy samples accept bodies of 30 MB, so this leaves room for the form.
pub const MAX_FILE_KB: u64 = 25 * 1024;
/// Longest side of an image, in pixels.
pub const MAX_IMAGE_SIDE: u32 = 12_000;
/// Most pixels of an image; a small file can still unpack into gigabytes.
pub const MAX_IMAGE_PIXELS: u64 = 60_000_000;
/// Folders below a category (and its store folder).
pub const MAX_FOLDER_DEPTH: usize = 4;
/// Longest folder name.
pub const MAX_FOLDER_NAME: usize = 50;
/// Folder next to the files that holds their thumbnails; never listed and never a folder of the owner.
pub const THUMBS: &str = "thumbs";
/// Longest side of a thumbnail, in pixels.
pub const THUMB_SIDE: u32 = 320;
/// Longest readable part of a stored file name.
const MAX_STEM: usize = 60;
/// Readable part of a file whose own name has no letter left after cleaning (`画像.png`).
const FALLBACK_STEM: &str = "file";

/// A type of file the library takes, recognised by the file's contents.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// JPEG image.
    Jpeg,
    /// PNG image.
    Png,
    /// GIF image.
    Gif,
    /// WebP image.
    Webp,
    /// PDF document.
    Pdf,
    /// Word document.
    Docx,
    /// Excel workbook.
    Xlsx,
}

impl MediaKind {
    /// Every kind.
    pub const ALL: [Self; 7] = [
        Self::Jpeg,
        Self::Png,
        Self::Gif,
        Self::Webp,
        Self::Pdf,
        Self::Docx,
        Self::Xlsx,
    ];

    /// Media type read from the contents of a file of this kind.
    pub const fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Pdf => "application/pdf",
            Self::Docx => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Self::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        }
    }

    /// Extension a stored file of this kind gets, whatever extension it came with.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
        }
    }

    /// Whether it is a picture.
    pub const fn is_image(self) -> bool {
        matches!(self, Self::Jpeg | Self::Png | Self::Gif | Self::Webp)
    }

    /// Kind of a file whose contents are of type `mime`; `None` for a type the library does not take (SVG and HTML may
    /// carry scripts, plain text cannot be recognised).
    pub fn of_mime(mime: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.mime() == mime)
    }

    /// Kind of a file already in the library, by its extension.
    pub fn of_name(name: &str) -> Option<Self> {
        let extension = extension_of(name)?.to_ascii_lowercase();
        if extension == "jpeg" {
            return Some(Self::Jpeg);
        }
        Self::ALL.into_iter().find(|kind| kind.extension() == extension)
    }
}

/// What a category accepts.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAccepts {
    /// Pictures only.
    Images,
    /// Pictures, PDF, Word and Excel files.
    Documents,
}

impl MediaAccepts {
    /// Whether a file of `kind` may go into the category.
    pub const fn allows(self, kind: MediaKind) -> bool {
        match self {
            Self::Images => kind.is_image(),
            Self::Documents => true,
        }
    }

    /// Extensions offered in the browser's file dialog, as an `accept` attribute.
    pub fn accept_attribute(self) -> String {
        MediaKind::ALL
            .into_iter()
            .filter(|kind| self.allows(*kind))
            .map(MediaKind::mime)
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// A category of the media library (`banner`, `product`…): the first folder below the media root.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaCategory {
    /// Folder name: `[a-z0-9_-]`.
    pub key: String,
    /// Translation key of the name shown to the owner.
    pub label: String,
    /// What it accepts.
    pub accepts: MediaAccepts,
    /// Position (ascending, then key).
    pub order: i32,
}

impl MediaCategory {
    /// A category of pictures.
    pub fn images(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            accepts: MediaAccepts::Images,
            order: 0,
        }
    }

    /// A category that also takes documents.
    pub fn documents(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            accepts: MediaAccepts::Documents,
            ..Self::images(key, label)
        }
    }

    /// Sets the position.
    #[must_use]
    pub fn order(mut self, order: i32) -> Self {
        self.order = order;
        self
    }

    /// Whether `key` can be a folder below the media root.
    pub fn valid_key(key: &str) -> bool {
        (1..=30).contains(&key.len())
            && key != THUMBS
            && key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    }
}

/// Why a file, a name or a folder is refused.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MediaRefusal {
    /// The contents are not of a type the category takes.
    #[error("file type not accepted")]
    Type,
    /// An image that cannot be read.
    #[error("image cannot be read")]
    Unreadable,
    /// An image with too many pixels.
    #[error("image too large")]
    Dimensions,
    /// Not a name a file or a folder may have.
    #[error("invalid name")]
    Name,
    /// The path would not fit the columns that store it.
    #[error("path too long")]
    TooLong,
    /// More folders inside each other than allowed.
    #[error("too many folder levels")]
    TooDeep,
    /// A folder of that name exists.
    #[error("folder exists")]
    Exists,
    /// The folder still holds files or folders.
    #[error("folder not empty")]
    NotEmpty,
    /// The disk of the site is nearly full.
    #[error("no room on the disk")]
    NoRoom,
    /// The file or folder is not there (any more).
    #[error("not found")]
    Missing,
}

/// Checks the size in pixels of an image, read from its header.
///
/// # Errors
///
/// [`MediaRefusal::Dimensions`] beyond [`MAX_IMAGE_SIDE`] or [`MAX_IMAGE_PIXELS`]; [`MediaRefusal::Unreadable`] for an
/// image without pixels.
pub fn check_dimensions(width: u32, height: u32) -> Result<(), MediaRefusal> {
    if width == 0 || height == 0 {
        return Err(MediaRefusal::Unreadable);
    }
    let pixels = u64::from(width) * u64::from(height);
    if width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE || pixels > MAX_IMAGE_PIXELS {
        return Err(MediaRefusal::Dimensions);
    }
    Ok(())
}

/// The folder an administrator works in: a category, the store the server settled, and folders below them. Built only
/// from checked parts, so its path never leaves the store's part of the media tree.
///
/// AI-DLC: unit admin-shell · story US-admin-lfm-working-dir
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaFolder {
    base: String,
    segments: Vec<String>,
}

impl MediaFolder {
    /// Folder `below` (`""` or `summer/2026`) of `store` in `category`.
    ///
    /// # Errors
    ///
    /// [`MediaRefusal::Name`] for a segment that is not a folder name, [`MediaRefusal::TooDeep`],
    /// [`MediaRefusal::TooLong`].
    pub fn new(category: &MediaCategory, store: &StoreId, below: &str) -> Result<Self, MediaRefusal> {
        let base = store_folder(MEDIA_ROOT, &category.key, store)
            .trim_start_matches(MEDIA_ROOT)
            .trim_start_matches('/')
            .to_owned();
        let segments: Vec<String> = if below.is_empty() {
            Vec::new()
        } else {
            below.split('/').map(str::to_owned).collect()
        };
        if segments.len() > MAX_FOLDER_DEPTH {
            return Err(MediaRefusal::TooDeep);
        }
        if !segments.iter().all(|segment| is_folder_name(segment)) {
            return Err(MediaRefusal::Name);
        }
        let folder = Self { base, segments };
        check_url(&folder.url())?;
        Ok(folder)
    }

    /// The folder `name` directly inside this one.
    ///
    /// # Errors
    ///
    /// Those of [`Self::new`].
    pub fn child(&self, name: &str) -> Result<Self, MediaRefusal> {
        if self.segments.len() >= MAX_FOLDER_DEPTH {
            return Err(MediaRefusal::TooDeep);
        }
        if !is_folder_name(name) {
            return Err(MediaRefusal::Name);
        }
        let mut child = self.clone();
        child.segments.push(name.to_owned());
        check_url(&child.url())?;
        Ok(child)
    }

    /// Path on the media disk.
    pub fn path(&self) -> String {
        std::iter::once(self.base.as_str())
            .chain(self.segments.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Path below the category and store, as the browser sends it back.
    pub fn below(&self) -> String {
        self.segments.join("/")
    }

    /// Whether it is the top folder of the category (or of the store in it), which cannot be deleted.
    pub fn is_top(&self) -> bool {
        self.segments.is_empty()
    }

    /// Path of the file `name` on the media disk.
    pub fn file(&self, name: &str) -> String {
        format!("{}/{name}", self.path())
    }

    /// Path of the thumbnail of the file `name` on the media disk.
    pub fn thumb(&self, name: &str) -> String {
        thumb_of(&self.file(name))
    }

    /// Public address of the folder.
    fn url(&self) -> String {
        format!("{MEDIA_ROOT}/{}", self.path())
    }
}

/// Address of the file at `path` of the media disk when a record may store it: `None` for a file put there by hand under
/// a name the records refuse (spaces, accents), which must be renamed first.
pub fn public_url(path: &str) -> Option<String> {
    let url = format!("{MEDIA_ROOT}/{path}");
    match normalize(&url) {
        Ok(Some(normalized)) if normalized == url => Some(url),
        _ => None,
    }
}

/// Path of the thumbnail of the file at `path` of the media disk; always a JPEG.
pub fn thumb_of(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((folder, name)) => format!("{folder}/{THUMBS}/{name}.jpg"),
        None => format!("{THUMBS}/{path}.jpg"),
    }
}

/// Name a file is stored under: the readable part of the name it came with, `token` (random, so a file never replaces
/// another one) and the extension of its real kind.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub fn stored_name(client_name: &str, token: &str, kind: MediaKind) -> String {
    let stem = match client_name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => client_name,
    };
    renamed(stem, token, kind.extension())
}

/// New name `wanted` of a stored file that keeps `extension`.
pub fn renamed(wanted: &str, token: &str, extension: &str) -> String {
    let stem = clean(wanted, MAX_STEM);
    let stem = if stem.is_empty() { FALLBACK_STEM } else { &stem };
    format!("{stem}-{token}.{extension}")
}

/// Folder name made from what the owner typed (`Khuyến mãi hè` → `khuyen-mai-he`).
///
/// # Errors
///
/// [`MediaRefusal::Name`] when no usable character is left or the name is reserved.
pub fn folder_name(typed: &str) -> Result<String, MediaRefusal> {
    let name = clean(typed, MAX_FOLDER_NAME);
    if is_folder_name(&name) {
        Ok(name)
    } else {
        Err(MediaRefusal::Name)
    }
}

/// Checks the name of a file already in the library, sent back by the browser: one plain segment. Accents and spaces are
/// accepted, so that a file copied by hand can be renamed or deleted.
///
/// # Errors
///
/// [`MediaRefusal::Name`].
pub fn check_file_name(name: &str) -> Result<(), MediaRefusal> {
    let plain = !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'));
    if plain { Ok(()) } else { Err(MediaRefusal::Name) }
}

/// Extension of a file name, if it has one.
pub fn extension_of(name: &str) -> Option<&str> {
    name.rsplit_once('.')
        .filter(|(stem, extension)| !stem.is_empty() && !extension.is_empty())
        .map(|(_, extension)| extension)
}

/// `text` reduced to `[a-z0-9_-]`, at most `max` characters, without a dash at either end.
fn clean(text: &str, max: usize) -> String {
    let mut out = String::new();
    for c in word_format_url(text).chars() {
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' {
            c
        } else {
            '-'
        };
        if c == '-' && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        if out.len() == max {
            break;
        }
        out.push(c);
    }
    out.trim_end_matches('-').to_owned()
}

/// Whether `name` may be a folder of the owner: characters a stored path accepts, not hidden, and neither the thumbnail
/// folder nor a store id (which would make a shared file look like a store's).
fn is_folder_name(name: &str) -> bool {
    // WHY upper case: on a disk that ignores case, `sto-…` is the folder of the store `STO-…`.
    let store_id = StoreId::parse(&name.to_ascii_uppercase()).is_ok_and(|store| !store.is_root());
    (1..=MAX_FOLDER_NAME).contains(&name.len())
        && !name.starts_with('.')
        && !name.eq_ignore_ascii_case(THUMBS)
        && !store_id
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Checks that an address fits the rules and columns of the records that will store it.
///
/// # Errors
///
/// [`MediaRefusal::TooLong`] or [`MediaRefusal::Name`].
pub fn check_url(url: &str) -> Result<(), MediaRefusal> {
    match normalize(url) {
        Ok(_) => Ok(()),
        Err(MediaPathError::TooLong) => Err(MediaRefusal::TooLong),
        Err(_) => Err(MediaRefusal::Name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin_shell::domain::media_path::check_owned;

    const A: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

    fn banner() -> MediaCategory {
        MediaCategory::images("banner", "admin.media.category.banner")
    }

    fn store() -> StoreId {
        StoreId::parse(A).unwrap()
    }

    #[test]
    fn only_pictures_and_office_documents_are_kinds() {
        for kind in MediaKind::ALL {
            assert_eq!(MediaKind::of_mime(kind.mime()), Some(kind));
            assert_eq!(MediaKind::of_name(&format!("a.{}", kind.extension())), Some(kind));
        }
        for mime in [
            "image/svg+xml",
            "text/html",
            "text/plain",
            "application/zip",
            "image/bmp",
            "",
        ] {
            assert_eq!(MediaKind::of_mime(mime), None, "{mime}");
        }
        assert_eq!(MediaKind::of_name("photo.JPEG"), Some(MediaKind::Jpeg));
        assert_eq!(MediaKind::of_name(".jpg"), None);
        assert_eq!(MediaKind::of_name("logo.svg"), None);
    }

    #[test]
    fn documents_only_go_where_documents_are_accepted() {
        assert!(MediaAccepts::Images.allows(MediaKind::Webp));
        assert!(!MediaAccepts::Images.allows(MediaKind::Pdf));
        assert!(MediaAccepts::Documents.allows(MediaKind::Pdf) && MediaAccepts::Documents.allows(MediaKind::Png));
        assert_eq!(
            MediaAccepts::Images.accept_attribute(),
            "image/jpeg,image/png,image/gif,image/webp"
        );
    }

    #[test]
    fn stored_names_are_clean_and_carry_the_real_extension() {
        let name = |client: &str| stored_name(client, "k3v9xq", MediaKind::Png);
        assert_eq!(name("Áo thun Đỏ (2026).PNG"), "ao-thun-do-2026-k3v9xq.png");
        assert_eq!(name("shell.php.png"), "shell-php-k3v9xq.png");
        assert_eq!(name("../../etc/passwd"), "file-k3v9xq.png");
        assert_eq!(name("画像.png"), "file-k3v9xq.png");
        assert_eq!(name(".htaccess"), "htaccess-k3v9xq.png");
        assert_eq!(name(""), "file-k3v9xq.png");
        assert!(name(&"a".repeat(500)).len() <= 60 + 11);
    }

    #[test]
    fn a_folder_stays_in_the_part_of_its_store() {
        let own = MediaFolder::new(&banner(), &store(), "summer/2026").unwrap();
        assert_eq!(own.path(), format!("banner/{A}/summer/2026"));
        assert_eq!(own.below(), "summer/2026");
        let shared = MediaFolder::new(&banner(), &StoreId::root(), "").unwrap();
        assert_eq!(shared.path(), "banner");
        assert!(shared.is_top() && !own.is_top());
        let url = public_url(&own.file("a.png")).unwrap();
        assert!(check_owned(&url, &store(), MEDIA_ROOT).is_ok());
        assert!(check_owned(&url, &StoreId::root(), MEDIA_ROOT).is_err());
    }

    #[test]
    fn folders_never_leave_the_tree_or_enter_another_store() {
        for bad in [
            "..",
            "a/..",
            "../banner",
            "a//b",
            "/a",
            "a/",
            ".",
            ".git",
            "%2e%2e",
            "a\\b",
            "thumbs",
            "a/Thumbs",
            A,
            "a b",
            "é",
            "a:b",
            "0",
            "sto-01j9zq7x8k3m4n5p6q7r8s9t0v",
        ] {
            assert_eq!(
                MediaFolder::new(&banner(), &StoreId::root(), bad).err(),
                Some(MediaRefusal::Name),
                "{bad}"
            );
        }
        assert!(MediaFolder::new(&banner(), &StoreId::root(), "1").is_ok());
        assert_eq!(
            MediaFolder::new(&banner(), &store(), "a/b/c/d/e").err(),
            Some(MediaRefusal::TooDeep)
        );
        let deep = MediaFolder::new(&banner(), &store(), "a/b/c/d").unwrap();
        assert_eq!(deep.child("e").err(), Some(MediaRefusal::TooDeep));
        assert_eq!(
            MediaFolder::new(&banner(), &store(), "a").unwrap().child("..").err(),
            Some(MediaRefusal::Name)
        );
        let long = ["x".repeat(50), "y".repeat(50), "z".repeat(50), "w".repeat(50)].join("/");
        assert!(MediaFolder::new(&banner(), &store(), &long).is_ok());
        let long_category = MediaCategory::images("c".repeat(30), "l");
        assert_eq!(
            MediaFolder::new(&long_category, &store(), &long).err(),
            Some(MediaRefusal::TooLong)
        );
    }

    #[test]
    fn typed_folder_names_are_cleaned_or_refused() {
        assert_eq!(folder_name(" Khuyến mãi Hè! ").unwrap(), "khuyen-mai-he");
        assert_eq!(folder_name("../a").unwrap(), "a");
        for bad in ["", "   ", "画像", "Thumbs", "0"] {
            assert_eq!(folder_name(bad), Err(MediaRefusal::Name), "{bad}");
        }
    }

    #[test]
    fn file_names_sent_back_are_one_plain_segment() {
        assert!(check_file_name("Ảnh cũ (1).png").is_ok());
        for bad in ["", "..", ".env", "a/b.png", "a\\b.png", "c:x", "a\0.png", "a\n.png"] {
            assert_eq!(check_file_name(bad), Err(MediaRefusal::Name), "{bad:?}");
        }
    }

    #[test]
    fn a_file_with_a_name_records_refuse_has_no_address() {
        assert_eq!(public_url("banner/a.png").as_deref(), Some("/data/banner/a.png"));
        assert_eq!(public_url("banner/a b.png"), None);
        assert_eq!(public_url(&format!("banner/{}.png", "a".repeat(260))), None);
    }

    #[test]
    fn thumbnails_sit_beside_their_file() {
        let folder = MediaFolder::new(&banner(), &StoreId::root(), "summer").unwrap();
        assert_eq!(folder.thumb("a.png"), "banner/summer/thumbs/a.png.jpg");
        assert_eq!(thumb_of("a.png"), "thumbs/a.png.jpg");
    }

    #[test]
    fn oversized_images_are_refused_by_their_header() {
        assert!(check_dimensions(4000, 3000).is_ok());
        assert!(check_dimensions(12_000, 5000).is_ok());
        assert_eq!(check_dimensions(12_001, 1), Err(MediaRefusal::Dimensions));
        assert_eq!(check_dimensions(9000, 9000), Err(MediaRefusal::Dimensions));
        assert_eq!(check_dimensions(0, 10), Err(MediaRefusal::Unreadable));
    }

    #[test]
    fn category_keys_are_folder_names() {
        for good in ["banner", "cms-image", "a_1"] {
            assert!(MediaCategory::valid_key(good), "{good}");
        }
        for bad in ["", "Banner", "a.b", "a/b", "a:b", "..", "thumbs", &"a".repeat(31)] {
            assert!(!MediaCategory::valid_key(bad), "{bad}");
        }
    }
}
