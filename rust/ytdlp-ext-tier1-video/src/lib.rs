#![forbid(unsafe_code)]
//! Wave 5 Tier-1 non-adult video platform extractors for `yt-dlp-rs`.
//!
//! Provides native Rust `InfoExtractor` implementations and JSON/HTML parsers for:
//! - Niconico (`NiconicoIE`, `NiconicoPlaylistIE`, `NiconicoUserIE`, `NiconicoLiveIE`)
//! - VK (`VKIE`, `VKUserVideosIE`, `VKWallPostIE`, `VKPlayIE`)
//! - Odnoklassniki (`OdnoklassnikiIE`)
//! - Rutube (`RutubeIE`, `RutubeChannelIE`, `RutubeEmbedIE`, `RutubePlaylistIE`)
//! - PeerTube (`PeerTubeIE`, `PeerTubePlaylistIE`)
//! - Nebula (`NebulaIE`, `NebulaClassIE`, `NebulaSubscriptionsIE`)
//! - Dropout (`DropoutIE`, `DropoutSeasonIE`)
//! - Floatplane (`FloatplaneIE`, `FloatplaneChannelIE`)
//! - Streamable (`StreamableIE`)
//! - Wistia (`WistiaIE`, `WistiaPlaylistIE`, `WistiaChannelIE`)

mod common;
pub mod dropout;
pub mod floatplane;
pub mod nebula;
pub mod niconico;
pub mod odnoklassniki;
pub mod peertube;
pub mod rutube;
pub mod streamable;
pub mod vk;
pub mod wistia;

use ytdlp_extractors::InfoExtractor;

pub use dropout::{DropoutIE, DropoutSeasonIE};
pub use floatplane::{FloatplaneChannelIE, FloatplaneIE};
pub use nebula::{NebulaClassIE, NebulaIE, NebulaSubscriptionsIE};
pub use niconico::{NiconicoIE, NiconicoLiveIE, NiconicoPlaylistIE, NiconicoUserIE};
pub use odnoklassniki::OdnoklassnikiIE;
pub use peertube::{PeerTubeIE, PeerTubePlaylistIE};
pub use rutube::{RutubeChannelIE, RutubeEmbedIE, RutubeIE, RutubePlaylistIE};
pub use streamable::StreamableIE;
pub use vk::{VKIE, VKPlayIE, VKUserVideosIE, VKWallPostIE};
pub use wistia::{WistiaChannelIE, WistiaIE, WistiaPlaylistIE};

/// Return all 26 Tier-1 non-adult video platform extractors in precedence order.
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    vec![
        // Niconico
        Box::new(NiconicoPlaylistIE),
        Box::new(NiconicoUserIE),
        Box::new(NiconicoLiveIE),
        Box::new(NiconicoIE),
        // VK
        Box::new(VKUserVideosIE),
        Box::new(VKWallPostIE),
        Box::new(VKPlayIE),
        Box::new(VKIE),
        // Odnoklassniki
        Box::new(OdnoklassnikiIE),
        // Rutube
        Box::new(RutubeEmbedIE),
        Box::new(RutubePlaylistIE),
        Box::new(RutubeChannelIE),
        Box::new(RutubeIE),
        // PeerTube
        Box::new(PeerTubePlaylistIE),
        Box::new(PeerTubeIE),
        // Nebula (specific before class)
        Box::new(NebulaIE),
        Box::new(NebulaSubscriptionsIE),
        Box::new(NebulaClassIE),
        // Dropout (video before season)
        Box::new(DropoutIE),
        Box::new(DropoutSeasonIE),
        // Floatplane
        Box::new(FloatplaneIE),
        Box::new(FloatplaneChannelIE),
        // Streamable
        Box::new(StreamableIE),
        // Wistia
        Box::new(WistiaPlaylistIE),
        Box::new(WistiaChannelIE),
        Box::new(WistiaIE),
    ]
}
