//! Catalog of 1,348 non-adult site extractors generated from `yt-dlp` catalog specs.

#![forbid(unsafe_code)]

pub mod runtime;
pub mod specs_a_e;
pub mod specs_f_l;
pub mod specs_m_r;
pub mod specs_s_z;

/// Static metadata specification for a cataloged `yt-dlp` extractor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogSpec {
    /// Canonical extractor key (e.g., `"TenPlay"`).
    pub ie_key: &'static str,
    /// Human-readable or yt-dlp `IE_NAME` (may be empty if not set).
    pub ie_name: &'static str,
    /// Optional extractor description (`IE_DESC`).
    pub ie_desc: &'static str,
    /// Whether the extractor is marked working in `yt-dlp`.
    pub working: bool,
    /// Normalized `VALID_URL` regular expression compatible with `fancy-regex`.
    pub valid_url: &'static str,
    /// Optional base extractor class hint (e.g., `"TurnerBaseIE"`, `"ThePlatformIE"`).
    pub base_hint: Option<&'static str>,
    /// Known API / endpoint URLs referenced by the extractor.
    pub api_urls: &'static [&'static str],
}

pub use runtime::{CatalogExtractor, all_extractors, all_specs, find_matching_spec};
