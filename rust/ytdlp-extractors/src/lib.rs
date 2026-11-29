//! Native Rust extractors and format-selection crate for `yt-dlp-rs`.
//!
//! Provides:
//! - [`model`]: Core metadata types (`InfoDict`, `Format`, `Subtitle`, `Chapter`, `Thumbnail`,
//!   `ExtractorError`, and `trait InfoExtractor`).
//! - [`format_selector`]: `yt-dlp`-compatible `-f` format selection and `-S` format sorting.
//! - [`generic`]: `GenericIe` for direct media URLs, HTML5 media tags, OpenGraph/Twitter/JSON-LD,
//!   and M3U8/MPD discovery.
//! - [`youtube`]: `YoutubeIe`, Innertube client definitions, `ytInitialPlayerResponse` parser,
//!   `pot` (Proof-of-Origin Token + thread-safe LRU cache), and `jsc` (JS challenge solver framework).

pub mod format_selector;
pub mod generic;
pub mod model;
pub mod youtube;

pub use format_selector::{FormatSelector, FormatSort};
pub use generic::GenericIe;
pub use model::{
    Chapter, ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle,
    Thumbnail,
};
pub use youtube::YoutubeIe;
