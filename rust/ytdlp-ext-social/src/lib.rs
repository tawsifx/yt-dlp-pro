//! Social media video extractors for `yt-dlp-rs`.
//!
//! Implements extractors for:
//! - Twitter / X ([`twitter`])
//! - TikTok ([`tiktok`])
//! - Instagram ([`instagram`])
//! - Reddit ([`reddit`])
//! - Facebook ([`facebook`])

#![forbid(unsafe_code)]

pub mod common;
pub mod facebook;
pub mod instagram;
pub mod reddit;
pub mod tiktok;
pub mod twitter;

pub use facebook::{FacebookIe, FacebookPluginsVideoIe, FacebookReelIe};
pub use instagram::{InstagramIe, InstagramStoryIe, InstagramUserIe};
pub use reddit::RedditIe;
pub use tiktok::{TikTokIe, TikTokLiveIe, TikTokSoundIe, TikTokUserIe, TikTokVmIe};
pub use twitter::{
    TwitterAmplifyIe, TwitterBroadcastIe, TwitterCardIe, TwitterIe, TwitterSpacesIe,
};

use ytdlp_extractors::InfoExtractor;

/// Returns all 17 social media `InfoExtractor` instances in priority order.
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    vec![
        // Twitter / X
        Box::new(TwitterCardIe::new()),
        Box::new(TwitterAmplifyIe::new()),
        Box::new(TwitterBroadcastIe::new()),
        Box::new(TwitterSpacesIe::new()),
        Box::new(TwitterIe::new()),
        // TikTok
        Box::new(TikTokLiveIe::new()),
        Box::new(TikTokVmIe::new()),
        Box::new(TikTokSoundIe::new()),
        Box::new(TikTokUserIe::new()),
        Box::new(TikTokIe::new()),
        // Instagram
        Box::new(InstagramStoryIe::new()),
        Box::new(InstagramIe::new()),
        Box::new(InstagramUserIe::new()),
        // Reddit
        Box::new(RedditIe::new()),
        // Facebook
        Box::new(FacebookPluginsVideoIe::new()),
        Box::new(FacebookReelIe::new()),
        Box::new(FacebookIe::new()),
    ]
}
