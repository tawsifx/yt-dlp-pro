use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use lofty::config::WriteOptions;
use lofty::picture::Picture;
use lofty::prelude::*;
use lofty::tag::{Tag, TagType};

use super::common::{MediaInfo, PostProcessor};
use super::error::PostProcessError;

/// Native audio/video metadata & cover-art postprocessor backed by `lofty`
/// (supports MP4/M4A, FLAC, Ogg/Opus, MP3).
#[derive(Debug, Default)]
pub struct MetadataPostProcessor;

impl MetadataPostProcessor {
    pub fn new() -> Self {
        Self
    }
}

fn preferred_tag_type(ext: &str) -> TagType {
    match ext.to_ascii_lowercase().as_str() {
        "mp4" | "m4a" | "mov" | "3gp" => TagType::Mp4Ilst,
        "flac" | "ogg" | "opus" | "oga" => TagType::VorbisComments,
        _ => TagType::Id3v2,
    }
}

impl PostProcessor for MetadataPostProcessor {
    fn pp_name(&self) -> &str {
        "Metadata"
    }

    fn run(&self, info: &mut MediaInfo) -> Result<Vec<PathBuf>, PostProcessError> {
        let mut tagged_file = lofty::read_from_path(&info.filepath)
            .map_err(|e| PostProcessError::MetadataError(e.to_string()))?;

        let tag_type = tagged_file
            .primary_tag()
            .map(|t| t.tag_type())
            .unwrap_or_else(|| preferred_tag_type(&info.ext));

        if tagged_file.tag(tag_type).is_none() {
            tagged_file.insert_tag(Tag::new(tag_type));
        }

        let Some(tag) = tagged_file.tag_mut(tag_type) else {
            return Err(PostProcessError::MetadataError(
                "Unable to initialize metadata tag".to_string(),
            ));
        };

        if let Some(title) = &info.title {
            tag.set_title(title.clone());
        }
        if let Some(artist) = info.artist.as_ref().or(info.uploader.as_ref()) {
            tag.set_artist(artist.clone());
        }
        if let Some(album) = &info.album {
            tag.set_album(album.clone());
        }
        if let Some(desc) = &info.description {
            tag.set_comment(desc.clone());
        }
        if let Some(track) = info.track_number {
            tag.set_track(track);
        }
        if let Some(year) = info
            .upload_date
            .as_deref()
            .and_then(|d| d.get(..4))
            .and_then(|y| y.parse::<u16>().ok())
        {
            tag.set_date(lofty::tag::items::timestamp::Timestamp {
                year,
                ..Default::default()
            });
        }

        if let Some(thumb_path) = &info.thumbnail_path {
            let file = File::open(thumb_path)?;
            let mut reader = BufReader::new(file);
            let pic = Picture::from_reader(&mut reader)
                .map_err(|e| PostProcessError::MetadataError(format!("Cover art error: {e}")))?;
            tag.push_picture(pic);
        }

        tagged_file
            .save_to_path(&info.filepath, WriteOptions::default())
            .map_err(|e| PostProcessError::MetadataError(e.to_string()))?;

        Ok(Vec::new())
    }
}
