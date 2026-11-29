//! Tier 1 social, creator, and enterprise video extractors for `yt-dlp-rs`.
//!
//! Implements extractors for:
//! - Patreon ([`patreon`])
//! - Newgrounds ([`newgrounds`])
//! - Bluesky ([`bluesky`])
//! - Tumblr ([`tumblr`])
//! - Pinterest ([`pinterest`])
//! - Imgur ([`imgur`])
//! - LinkedIn ([`linkedin`])
//! - Loom ([`loom`])
//! - Vidyard ([`vidyard`])

#![forbid(unsafe_code)]

pub mod bluesky;
pub mod common;
pub mod imgur;
pub mod linkedin;
pub mod loom;
pub mod newgrounds;
pub mod patreon;
pub mod pinterest;
pub mod tumblr;
pub mod vidyard;

pub use bluesky::BlueskyIe;
pub use imgur::{ImgurAlbumIe, ImgurGalleryIe, ImgurIe};
pub use linkedin::{LinkedInEventsIe, LinkedInIe, LinkedInLearningCourseIe, LinkedInLearningIe};
pub use loom::{LoomFolderIe, LoomIe};
pub use newgrounds::{NewgroundsIe, NewgroundsPlaylistIe, NewgroundsUserIe};
pub use patreon::{PatreonCampaignIe, PatreonIe};
pub use pinterest::{PinterestCollectionIe, PinterestIe};
pub use tumblr::TumblrIe;
pub use vidyard::VidyardIe;

use ytdlp_extractors::InfoExtractor;

/// Returns all 19 `InfoExtractor` instances in priority order.
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    vec![
        // Patreon
        Box::new(PatreonIe::new()),
        Box::new(PatreonCampaignIe::new()),
        // Newgrounds
        Box::new(NewgroundsIe::new()),
        Box::new(NewgroundsPlaylistIe::new()),
        Box::new(NewgroundsUserIe::new()),
        // Bluesky
        Box::new(BlueskyIe::new()),
        // Tumblr
        Box::new(TumblrIe::new()),
        // Pinterest
        Box::new(PinterestIe::new()),
        Box::new(PinterestCollectionIe::new()),
        // Imgur
        Box::new(ImgurGalleryIe::new()),
        Box::new(ImgurAlbumIe::new()),
        Box::new(ImgurIe::new()),
        // LinkedIn
        Box::new(LinkedInIe::new()),
        Box::new(LinkedInLearningIe::new()),
        Box::new(LinkedInLearningCourseIe::new()),
        Box::new(LinkedInEventsIe::new()),
        // Loom
        Box::new(LoomFolderIe::new()),
        Box::new(LoomIe::new()),
        // Vidyard
        Box::new(VidyardIe::new()),
    ]
}
