//! Wave 5 Tier-1 public broadcaster extractors for `yt-dlp-rs`.
//!
//! Covers 10 major public broadcasters (35 extractors):
//! - ARTE (`arte.py`): `ArteTVIE`, `ArteTVEmbedIE`, `ArteTVPlaylistIE`, `ArteTVCategoryIE`
//! - ARD (`ard.py`): `ARDBetaMediathekIE`, `ARDIE`, `ARDMediathekIE`
//! - ZDF (`zdf.py`): `ZDFIE`, `ZDFChannelIE`
//! - France TV (`francetv.py`): `FranceTVIE`, `FranceTVSiteIE`, `FranceTVInfoIE`
//! - RAI (`rai.py`): `RaiPlayIE`, `RaiPlayLiveIE`, `RaiPlayPlaylistIE`, `RaiNewsIE`
//! - RTVE (`rtve.py`): `RTVEALaCartaIE`, `RTVEAudioIE`, `RTVELiveIE`, `RTVEInfantilIE`
//! - SVT (`svt.py`): `SVTIE`, `SVTPlayIE`, `SVTSeriesIE`, `SVTPageIE`
//! - NRK (`nrk.py`): `NRKIE`, `NRKPlaylistIE`, `NRKTVIE`, `NRKTVEpisodeIE`, `NRKTVSeriesIE`
//! - PBS (`pbs.py`): `PBSIE`, `PBSKidsIE`
//! - CBC (`cbc.py`): `CBCIE`, `CBCPlayerIE`, `CBCGemIE`, `CBCGemLiveIE`

#![forbid(unsafe_code)]

pub mod ard;
pub mod arte;
pub mod cbc;
pub mod francetv;
pub mod nrk;
pub mod pbs;
pub mod rai;
pub mod rtve;
pub mod svt;
pub mod util;
pub mod zdf;

pub use ard::{ARDBetaMediathekIE, ARDIE, ARDMediathekIE};
pub use arte::{ArteTVCategoryIE, ArteTVEmbedIE, ArteTVIE, ArteTVPlaylistIE};
pub use cbc::{CBCGemIE, CBCGemLiveIE, CBCIE, CBCPlayerIE};
pub use francetv::{FranceTVIE, FranceTVInfoIE, FranceTVSiteIE};
pub use nrk::{NRKIE, NRKPlaylistIE, NRKTVEpisodeIE, NRKTVIE, NRKTVSeriesIE};
pub use pbs::{PBSIE, PBSKidsIE};
pub use rai::{RaiNewsIE, RaiPlayIE, RaiPlayLiveIE, RaiPlayPlaylistIE};
pub use rtve::{RTVEALaCartaIE, RTVEAudioIE, RTVEInfantilIE, RTVELiveIE};
pub use svt::{SVTIE, SVTPageIE, SVTPlayIE, SVTSeriesIE};
pub use zdf::{ZDFChannelIE, ZDFIE};

use ytdlp_extractors::InfoExtractor;

/// Returns all 35 Wave 5 Tier-1 public broadcaster extractors.
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    vec![
        Box::new(ArteTVIE),
        Box::new(ArteTVEmbedIE),
        Box::new(ArteTVPlaylistIE),
        Box::new(ArteTVCategoryIE),
        Box::new(ARDBetaMediathekIE),
        Box::new(ARDIE),
        Box::new(ARDMediathekIE),
        Box::new(ZDFIE),
        Box::new(ZDFChannelIE),
        Box::new(FranceTVIE),
        Box::new(FranceTVSiteIE),
        Box::new(FranceTVInfoIE),
        Box::new(RaiPlayIE),
        Box::new(RaiPlayLiveIE),
        Box::new(RaiPlayPlaylistIE),
        Box::new(RaiNewsIE),
        Box::new(RTVEALaCartaIE),
        Box::new(RTVEAudioIE),
        Box::new(RTVELiveIE),
        Box::new(RTVEInfantilIE),
        Box::new(SVTIE),
        Box::new(SVTPlayIE),
        Box::new(SVTSeriesIE),
        Box::new(SVTPageIE),
        Box::new(NRKIE),
        Box::new(NRKPlaylistIE),
        Box::new(NRKTVIE),
        Box::new(NRKTVEpisodeIE),
        Box::new(NRKTVSeriesIE),
        Box::new(PBSIE),
        Box::new(PBSKidsIE),
        Box::new(CBCIE),
        Box::new(CBCPlayerIE),
        Box::new(CBCGemIE),
        Box::new(CBCGemLiveIE),
    ]
}
