//! Which store an image or file path belongs to (ADR-front-admin-store-partitioned-media-paths): the media tree
//! keeps the files of store `S` under `<media root>/<category>/<S>/…` and the root store's files outside every store
//! folder, as S-Cart PHP's file manager does (`gp247_process_private_folder`). Content of a store may only point at
//! that store's files; the rule lives here once so the admin screens and the media library agree.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-story US-FADM-store-single-owner
// @aidlc-adr ADR-front-admin-store-partitioned-media-paths
// @aidlc-adr ADR-admin-shell-media-manager

use crate::kernel::StoreId;

/// Public URL root of the media tree.
pub const MEDIA_ROOT: &str = "/data";
/// Longest stored path (the `image` columns).
pub const MAX_PATH_LEN: usize = 255;

/// Owner of a media path.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaOwner {
    /// A file in the folder of this store.
    Store(StoreId),
    /// A file outside every store folder (content of the root store).
    Shared,
}

/// Why a path is refused.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MediaPathError {
    /// Not a plain path inside the media tree (scheme, `..`, unexpected characters, outside the root).
    #[error("not a path in the media tree")]
    NotMediaPath,
    /// Longer than [`MAX_PATH_LEN`].
    #[error("path too long")]
    TooLong,
    /// A file of another store (or a store file used by root content).
    #[error("file of another store")]
    OtherStore,
}

/// Normalized form of `path`: trimmed, one leading `/`; `None` for an empty path.
///
/// # Errors
///
/// [`MediaPathError::NotMediaPath`] for a scheme (`http:`, `data:`, `javascript:`…), a protocol-relative `//`,
/// a backslash, an empty, `.` or `..` segment, or a character outside `[A-Za-z0-9._/-]` (`%` is refused: a browser
/// decodes `%2e%2e` to `..` after the check, which would leave the store's folder);
/// [`MediaPathError::TooLong`] beyond [`MAX_PATH_LEN`].
pub fn normalize(path: &str) -> Result<Option<String>, MediaPathError> {
    let path = path.trim();
    if path.is_empty() {
        return Ok(None);
    }
    if path.chars().count() > MAX_PATH_LEN {
        return Err(MediaPathError::TooLong);
    }
    if path.starts_with("//")
        || !path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
    {
        return Err(MediaPathError::NotMediaPath);
    }
    let body = path.trim_start_matches('/');
    if body
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err(MediaPathError::NotMediaPath);
    }
    Ok(Some(format!("/{body}")))
}

/// Owner of `path` in the media tree rooted at `root` (`/data`).
///
/// # Errors
///
/// [`normalize`] errors, or [`MediaPathError::NotMediaPath`] for a path outside `root` or for an empty path.
pub fn classify(path: &str, root: &str) -> Result<MediaOwner, MediaPathError> {
    let path = normalize(path)?.ok_or(MediaPathError::NotMediaPath)?;
    let root = root.trim_end_matches('/');
    let inside = path
        .strip_prefix(root)
        .and_then(|rest| rest.strip_prefix('/'))
        .ok_or(MediaPathError::NotMediaPath)?;
    let mut segments = inside.split('/');
    let _category = segments.next();
    let store_segment = segments.next();
    // WHY: only a deeper segment can be a folder; `<root>/<category>/<file>` is a shared file named like an id.
    let has_more = segments.next().is_some();
    match store_segment.filter(|_| has_more).map(StoreId::parse) {
        Some(Ok(store)) if !store.is_global() => Ok(MediaOwner::Store(store)),
        _ => Ok(MediaOwner::Shared),
    }
}

/// Checks that `path` may be stored on a record of `owner`; returns the normalized path (`""` for none).
///
/// Content of a store uses only its own folder; content of the root store uses the shared part or its own `1`
/// folder.
///
/// # Errors
///
/// [`classify`] errors; [`MediaPathError::OtherStore`] for a file of another store.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub fn check_owned(path: &str, owner: &StoreId, root: &str) -> Result<String, MediaPathError> {
    let Some(normalized) = normalize(path)? else {
        return Ok(String::new());
    };
    match classify(&normalized, root)? {
        MediaOwner::Store(store) if &store == owner => Ok(normalized),
        MediaOwner::Shared if owner.is_root() => Ok(normalized),
        _ => Err(MediaPathError::OtherStore),
    }
}

/// Folder a store's files of `category` go to (`/data/banner/STO-…` or `/data/banner` for the root store).
pub fn store_folder(root: &str, category: &str, store: &StoreId) -> String {
    let root = root.trim_end_matches('/');
    if store.is_root() {
        format!("{root}/{category}")
    } else {
        format!("{root}/{category}/{}", store.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
    const B: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W";

    fn store(id: &str) -> StoreId {
        StoreId::parse(id).unwrap()
    }

    #[test]
    fn an_empty_path_is_no_image() {
        assert_eq!(normalize("  ").unwrap(), None);
        assert_eq!(check_owned("", &store(A), MEDIA_ROOT).unwrap(), "");
    }

    #[test]
    fn schemes_traversal_and_odd_characters_are_not_media_paths() {
        for bad in [
            "https://cdn.example/a.png",
            "http://x/a.png",
            "//evil.example/a.png",
            "data:image/png;base64,AAAA",
            "javascript:alert(1)",
            "/data/banner/../../etc/passwd",
            "/data/banner/./a.png",
            "/data//banner/a.png",
            "\\data\\banner\\a.png",
            "/data/banner/a b.png",
            "/data/banner/<x>.png",
            "/data/banner/a.png?x=1",
            "/data/banner/STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V/%2e%2e/x.png",
            "/data/banner/1/.%2e/x.png",
            "/data/banner/1/%2E%2E/x.png",
            "/data/banner/1%2fx.png",
        ] {
            assert_eq!(normalize(bad), Err(MediaPathError::NotMediaPath), "{bad}");
        }
        assert_eq!(
            normalize(&format!("/data/{}", "a".repeat(250))),
            Err(MediaPathError::TooLong)
        );
    }

    #[test]
    fn paths_are_trimmed_and_start_with_one_slash() {
        assert_eq!(
            normalize(" data/banner/a.png ").unwrap().as_deref(),
            Some("/data/banner/a.png")
        );
    }

    #[test]
    fn the_store_folder_names_the_owner() {
        assert_eq!(
            classify(&format!("/data/banner/{A}/x.png"), MEDIA_ROOT),
            Ok(MediaOwner::Store(store(A)))
        );
        assert_eq!(
            classify(&format!("/data/page/{A}/sub/x.png"), MEDIA_ROOT),
            Ok(MediaOwner::Store(store(A)))
        );
        assert_eq!(
            classify("/data/banner/1/x.png", MEDIA_ROOT),
            Ok(MediaOwner::Store(StoreId::root()))
        );
        assert_eq!(classify("/data/banner/x.png", MEDIA_ROOT), Ok(MediaOwner::Shared));
        assert_eq!(
            classify(&format!("/data/banner/{A}"), MEDIA_ROOT),
            Ok(MediaOwner::Shared)
        );
        assert_eq!(classify("/data/banner/0/x.png", MEDIA_ROOT), Ok(MediaOwner::Shared));
        assert_eq!(
            classify("/data/banner/shares/x.png", MEDIA_ROOT),
            Ok(MediaOwner::Shared)
        );
        assert_eq!(classify("/images/x.png", MEDIA_ROOT), Err(MediaPathError::NotMediaPath));
        assert_eq!(
            classify("/database/x.png", MEDIA_ROOT),
            Err(MediaPathError::NotMediaPath)
        );
    }

    #[test]
    fn a_store_uses_only_its_own_folder() {
        let own = format!("/data/banner/{A}/x.png");
        assert_eq!(check_owned(&own, &store(A), MEDIA_ROOT).unwrap(), own);
        assert_eq!(
            check_owned(&format!("/data/banner/{B}/x.png"), &store(A), MEDIA_ROOT),
            Err(MediaPathError::OtherStore)
        );
        assert_eq!(
            check_owned("/data/banner/x.png", &store(A), MEDIA_ROOT),
            Err(MediaPathError::OtherStore)
        );
    }

    #[test]
    fn root_content_uses_the_shared_part_or_its_own_folder() {
        let root = StoreId::root();
        assert!(check_owned("/data/banner/x.png", &root, MEDIA_ROOT).is_ok());
        assert!(check_owned("/data/banner/1/x.png", &root, MEDIA_ROOT).is_ok());
        assert_eq!(
            check_owned(&format!("/data/banner/{A}/x.png"), &root, MEDIA_ROOT),
            Err(MediaPathError::OtherStore)
        );
    }

    #[test]
    fn the_folder_of_a_store_is_offered_as_a_hint() {
        assert_eq!(store_folder("/data/", "banner", &StoreId::root()), "/data/banner");
        assert_eq!(store_folder("/data", "page", &store(A)), format!("/data/page/{A}"));
    }
}
