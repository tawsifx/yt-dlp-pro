//! Core utilities for the `yt-dlp` Rust port.
//!
//! Provides native Rust implementations of `yt-dlp`'s filename/path sanitization,
//! formatting and parsing helpers, `traverse_obj` JSON traversal, `Outtmpl`
//! template evaluation, WebVTT fragment parsing, and filesystem JSON caching.

pub mod cache;
pub mod format;
pub mod outtmpl;
pub mod sanitize;
pub mod traversal;
pub mod webvtt;
