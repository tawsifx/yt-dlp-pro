//! Wave 4 media & archive extractors for `yt-dlp-rs`.
//!
//! Covers:
//! - Bilibili (`bilibili.py`): `BiliBiliIE`, `BiliBiliBangumiIE`, `BilibiliSpaceVideoIE`, `BiliLiveIE`
//! - BBC (`bbc.py`): `BBCCoUkIE`, `BBCIE`, `BBCCoUkArticleIE`, `BBCCoUkIPlayerGroupIE`
//! - CNN (`cnn.py`): `CNNIE`, `CNNIndonesiaIE`
//! - LBRY / Odysee (`lbry.py`): `LBRYIE`, `LBRYChannelIE`, `LBRYPlaylistIE`
//! - Internet Archive (`archiveorg.py`): `ArchiveOrgIE`, `YoutubeWebArchiveIE`

#![forbid(unsafe_code)]

pub mod archiveorg;
pub mod bbc;
pub mod bilibili;
pub mod cnn;
pub mod lbry;
pub mod util;

pub use archiveorg::{ArchiveOrgIE, YoutubeWebArchiveIE};
pub use bbc::{BBCCoUkArticleIE, BBCCoUkIE, BBCCoUkIPlayerGroupIE, BBCIE};
pub use bilibili::{BiliBiliBangumiIE, BiliBiliIE, BiliLiveIE, BilibiliSpaceVideoIE};
pub use cnn::{CNNIE, CNNIndonesiaIE};
pub use lbry::{LBRYChannelIE, LBRYIE, LBRYPlaylistIE};

use ytdlp_extractors::InfoExtractor;

/// Returns all 15 Wave 4 media & archive extractors.
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    vec![
        Box::new(BiliBiliIE),
        Box::new(BiliBiliBangumiIE),
        Box::new(BilibiliSpaceVideoIE),
        Box::new(BiliLiveIE),
        Box::new(BBCCoUkIE),
        Box::new(BBCIE),
        Box::new(BBCCoUkArticleIE),
        Box::new(BBCCoUkIPlayerGroupIE),
        Box::new(CNNIE),
        Box::new(CNNIndonesiaIE),
        Box::new(LBRYIE),
        Box::new(LBRYChannelIE),
        Box::new(LBRYPlaylistIE),
        Box::new(ArchiveOrgIE),
        Box::new(YoutubeWebArchiveIE),
    ]
}
