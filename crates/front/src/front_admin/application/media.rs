//! Image paths of front CMS records belong to the store that owns the record (ADR-front-admin-store-partitioned-
//! media-paths): the shared rule of the core, its refusals as field rules, and the folder offered as a hint.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-002
// @aidlc-adr ADR-front-admin-store-partitioned-media-paths

use gp247_core::admin_shell::domain::media_path::{MEDIA_ROOT, MediaPathError, check_owned, store_folder};
use gp247_core::kernel::StoreId;

use crate::front_admin::domain::problems::FieldRule;

/// Media category of banner images.
pub const BANNER: &str = "banner";
/// Media category of page images.
pub const PAGE: &str = "page";

/// `raw` checked as an image of a record of `owner`, normalized (`""` for none).
///
/// # Errors
///
/// [`FieldRule::TooLong`], [`FieldRule::NotMediaPath`] or [`FieldRule::OtherStoreFile`].
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub fn image_path(raw: &str, owner: &StoreId) -> Result<String, FieldRule> {
    check_owned(raw, owner, MEDIA_ROOT).map_err(|error| match error {
        MediaPathError::TooLong => FieldRule::TooLong {
            max: gp247_core::admin_shell::domain::media_path::MAX_PATH_LEN,
        },
        MediaPathError::NotMediaPath => FieldRule::NotMediaPath,
        MediaPathError::OtherStore => FieldRule::OtherStoreFile,
    })
}

/// The image `raw` of a record of `owner` that already has the image `stored` (`""` for a new record): an unchanged
/// image is kept as it is, another one is checked by [`image_path`].
///
/// # Errors
///
/// Those of [`image_path`], for a changed image.
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub fn kept_or_checked(raw: &str, owner: &StoreId, stored: &str) -> Result<String, FieldRule> {
    // WHY: a new site uses pictures shipped with the release, outside the media folder; saving another field of such a
    // record must work, while a picture chosen now stays under the media rule.
    if !stored.is_empty() && raw.trim() == stored {
        return Ok(stored.to_owned());
    }
    image_path(raw, owner)
}

/// Folder where `owner`'s images of `category` live, shown under the image field.
pub fn folder_hint(category: &str, owner: &StoreId) -> String {
    store_folder(MEDIA_ROOT, category, owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_become_field_rules() {
        let store = StoreId::parse("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V").unwrap();
        assert_eq!(image_path("https://x/a.png", &store), Err(FieldRule::NotMediaPath));
        assert_eq!(image_path("/data/banner/a.png", &store), Err(FieldRule::OtherStoreFile));
        assert_eq!(
            image_path(&format!("/data/banner/{}/a.png", store.as_str()), &store).unwrap(),
            format!("/data/banner/{}/a.png", store.as_str())
        );
        assert_eq!(image_path("", &store).unwrap(), "");
        let shipped = "/vendor/front/a.jpg";
        assert_eq!(
            kept_or_checked(" /vendor/front/a.jpg ", &store, shipped).unwrap(),
            shipped
        );
        assert_eq!(
            kept_or_checked("/vendor/front/b.jpg", &store, shipped),
            Err(FieldRule::NotMediaPath)
        );
        assert_eq!(
            kept_or_checked("", &store, shipped).unwrap(),
            "",
            "a picture can be removed"
        );
        assert_eq!(kept_or_checked(shipped, &store, ""), Err(FieldRule::NotMediaPath));
        assert_eq!(folder_hint(PAGE, &StoreId::root()), "/data/page");
    }
}
