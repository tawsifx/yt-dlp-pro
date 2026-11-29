#![forbid(unsafe_code)]
//! Wave 5 Asian streaming, anime, and audio/talk extractors for `yt-dlp-rs`.
//!
//! Provides native Rust `InfoExtractor` implementations and JSON/HTML parsers for:
//! - Mixcloud (`MixcloudIE`, `MixcloudUserIE`, `MixcloudPlaylistIE`)
//! - Audiomack (`AudiomackIE`, `AudiomackAlbumIE`)
//! - TED (`TedTalkIE`, `TedSeriesIE`, `TedPlaylistIE`, `TedEmbedIE`)
//! - Crunchyroll (`CrunchyrollBetaIE`, `CrunchyrollBetaShowIE`, `CrunchyrollMusicIE`)
//! - AbemaTV (`AbemaTVIE`, `AbemaTVTitleIE`)
//! - TVer (`TVerIE`)
//! - NHK (`NhkVodIE`, `NhkVodProgramIE`, `NhkForSchoolBangumiIE`, `NhkRadioNewsPageIE`)
//! - iQIYI (`IqiyiIE`, `IqIE`)
//! - Youku (`YoukuIE`, `YoukuShowIE`)
//! - Naver (`NaverIE`, `NaverLiveIE`, `NaverNowIE`)

pub mod abema;
pub mod audiomack;
mod common;
pub mod crunchyroll;
pub mod iqiyi;
pub mod mixcloud;
pub mod naver;
pub mod nhk;
pub mod ted;
pub mod tver;
pub mod youku;

use ytdlp_extractors::InfoExtractor;

pub use abema::{AbemaTVIE, AbemaTVTitleIE};
pub use audiomack::{AudiomackAlbumIE, AudiomackIE};
pub use crunchyroll::{CrunchyrollBetaIE, CrunchyrollBetaShowIE, CrunchyrollMusicIE};
pub use iqiyi::{IqIE, IqiyiIE};
pub use mixcloud::{MixcloudIE, MixcloudPlaylistIE, MixcloudUserIE};
pub use naver::{NaverIE, NaverLiveIE, NaverNowIE};
pub use nhk::{NhkForSchoolBangumiIE, NhkRadioNewsPageIE, NhkVodIE, NhkVodProgramIE};
pub use ted::{TedEmbedIE, TedPlaylistIE, TedSeriesIE, TedTalkIE};
pub use tver::TVerIE;
pub use youku::{YoukuIE, YoukuShowIE};

/// Return all 26 Asian streaming, anime, and audio/talk extractors in precedence order.
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    vec![
        // Mixcloud (playlist & user before generic track)
        Box::new(MixcloudPlaylistIE),
        Box::new(MixcloudUserIE),
        Box::new(MixcloudIE),
        // Audiomack
        Box::new(AudiomackIE),
        Box::new(AudiomackAlbumIE),
        // TED
        Box::new(TedTalkIE),
        Box::new(TedSeriesIE),
        Box::new(TedPlaylistIE),
        Box::new(TedEmbedIE),
        // Crunchyroll (music before generic watch)
        Box::new(CrunchyrollMusicIE),
        Box::new(CrunchyrollBetaIE),
        Box::new(CrunchyrollBetaShowIE),
        // AbemaTV
        Box::new(AbemaTVIE),
        Box::new(AbemaTVTitleIE),
        // TVer
        Box::new(TVerIE),
        // NHK (specific VOD before program)
        Box::new(NhkVodIE),
        Box::new(NhkVodProgramIE),
        Box::new(NhkForSchoolBangumiIE),
        Box::new(NhkRadioNewsPageIE),
        // iQIYI
        Box::new(IqiyiIE),
        Box::new(IqIE),
        // Youku
        Box::new(YoukuIE),
        Box::new(YoukuShowIE),
        // Naver
        Box::new(NaverIE),
        Box::new(NaverLiveIE),
        Box::new(NaverNowIE),
    ]
}
