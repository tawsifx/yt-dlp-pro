#![forbid(unsafe_code)]
//! Wave 4 streaming and audio extractors for `yt-dlp-rs`.
//!
//! Provides native Rust `InfoExtractor` implementations and JSON/HTML parsers for:
//! - Twitch (`TwitchVodIE`, `TwitchStreamIE`, `TwitchClipsIE`, `TwitchCollectionIE`, `TwitchVideosIE`)
//! - Vimeo (`VimeoIE`, `VimeoAlbumIE`, `VimeoChannelIE`, `VimeoUserIE`, `VimeoOndemandIE`)
//! - Dailymotion (`DailymotionIE`, `DailymotionPlaylistIE`, `DailymotionUserIE`)
//! - SoundCloud (`SoundcloudIE`, `SoundcloudSetIE`, `SoundcloudUserIE`, `SoundcloudTrackStationIE`)
//! - Bandcamp (`BandcampIE`, `BandcampAlbumIE`, `BandcampWeeklyIE`, `BandcampUserIE`)
//! - Rumble (`RumbleIE`, `RumbleEmbedIE`, `RumbleChannelIE`)
//! - Kick (`KickIE`, `KickVODIE`, `KickClipIE`)

pub mod bandcamp;
mod common;
pub mod dailymotion;
pub mod kick;
pub mod rumble;
pub mod soundcloud;
pub mod twitch;
pub mod vimeo;

use ytdlp_extractors::InfoExtractor;

pub use bandcamp::{BandcampAlbumIE, BandcampIE, BandcampUserIE, BandcampWeeklyIE};
pub use dailymotion::{DailymotionIE, DailymotionPlaylistIE, DailymotionUserIE};
pub use kick::{KickClipIE, KickIE, KickVODIE};
pub use rumble::{RumbleChannelIE, RumbleEmbedIE, RumbleIE};
pub use soundcloud::{SoundcloudIE, SoundcloudSetIE, SoundcloudTrackStationIE, SoundcloudUserIE};
pub use twitch::{TwitchClipsIE, TwitchCollectionIE, TwitchStreamIE, TwitchVideosIE, TwitchVodIE};
pub use vimeo::{VimeoAlbumIE, VimeoChannelIE, VimeoIE, VimeoOndemandIE, VimeoUserIE};

/// Return all 27 streaming & audio extractors in precedence order.
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    vec![
        // Twitch (specific before generic stream)
        Box::new(TwitchVodIE),
        Box::new(TwitchCollectionIE),
        Box::new(TwitchVideosIE),
        Box::new(TwitchClipsIE),
        Box::new(TwitchStreamIE),
        // Vimeo (specific before generic user)
        Box::new(VimeoOndemandIE),
        Box::new(VimeoChannelIE),
        Box::new(VimeoAlbumIE),
        Box::new(VimeoIE),
        Box::new(VimeoUserIE),
        // Dailymotion
        Box::new(DailymotionIE),
        Box::new(DailymotionPlaylistIE),
        Box::new(DailymotionUserIE),
        // SoundCloud
        Box::new(SoundcloudSetIE),
        Box::new(SoundcloudTrackStationIE),
        Box::new(SoundcloudIE),
        Box::new(SoundcloudUserIE),
        // Bandcamp
        Box::new(BandcampWeeklyIE),
        Box::new(BandcampIE),
        Box::new(BandcampAlbumIE),
        Box::new(BandcampUserIE),
        // Rumble
        Box::new(RumbleEmbedIE),
        Box::new(RumbleChannelIE),
        Box::new(RumbleIE),
        // Kick
        Box::new(KickVODIE),
        Box::new(KickClipIE),
        Box::new(KickIE),
    ]
}
