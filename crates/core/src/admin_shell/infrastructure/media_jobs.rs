//! Background work of the media library: the small copies its grid shows.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

use laravel::queue::{Queueable, job};

use crate::admin_shell::application::media_library::make_thumbnail;

/// Makes the thumbnail of one picture.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, Queueable)]
pub struct MakeThumbnail {
    /// Path of the picture on the media disk.
    pub path: String,
}

#[job(name = "core.media.thumbnail", tries = 2, backoff = [30.seconds()])]
impl MakeThumbnail {
    async fn handle(self) -> laravel::Result<()> {
        make_thumbnail(&self.path).await
    }
}
