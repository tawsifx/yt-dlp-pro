//! Shared base extractors for `yt-dlp-rs`.
//!
//! Implements the 10 highest-leverage shared base extractors from `yt_dlp/extractor/`:
//! 1. `brightcove`: [`BrightcoveNewIe`], [`BrightcoveLegacyIe`]
//! 2. `theplatform`: [`ThePlatformIe`], [`ThePlatformFeedIe`]
//! 3. `kaltura`: [`KalturaIe`]
//! 4. `jwplatform`: [`JwPlatformIe`]
//! 5. `mtv`: [`MtvServicesBaseIe`], [`MtvIe`]
//! 6. `turner`: [`TurnerBaseIe`]
//! 7. `streaks`: [`StreaksBaseIe`]
//! 8. `amp`: [`AmpIe`]
//! 9. `anvato`: [`AnvatoIe`]
//! 10. `zype`: [`ZypeIe`]

#![forbid(unsafe_code)]

pub mod amp;
pub mod anvato;
pub mod brightcove;
pub mod helpers;
pub mod jwplatform;
pub mod kaltura;
pub mod mtv;
pub mod streaks;
pub mod theplatform;
pub mod turner;
pub mod zype;

use ytdlp_extractors::InfoExtractor;

pub use amp::AmpIe;
pub use anvato::AnvatoIe;
pub use brightcove::{BrightcoveLegacyIe, BrightcoveNewIe};
pub use jwplatform::JwPlatformIe;
pub use kaltura::KalturaIe;
pub use mtv::{MtvIe, MtvServicesBaseIe};
pub use streaks::StreaksBaseIe;
pub use theplatform::{ThePlatformFeedIe, ThePlatformIe};
pub use turner::TurnerBaseIe;
pub use zype::ZypeIe;

/// Return boxed instances of all 12 `InfoExtractor`s provided by `ytdlp-ext-bases`.
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    vec![
        Box::new(BrightcoveNewIe::new()),
        Box::new(BrightcoveLegacyIe::new()),
        Box::new(ThePlatformIe::new()),
        Box::new(ThePlatformFeedIe::new()),
        Box::new(KalturaIe::new()),
        Box::new(JwPlatformIe::new()),
        Box::new(MtvIe::new()),
        Box::new(TurnerBaseIe::new()),
        Box::new(StreaksBaseIe::new()),
        Box::new(AmpIe::new()),
        Box::new(AnvatoIe::new()),
        Box::new(ZypeIe::new()),
    ]
}
