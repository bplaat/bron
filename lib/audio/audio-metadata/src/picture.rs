/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use crate::bytes::Bytes;

/// What a picture shows, the picture types of ID3 and FLAC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PictureKind {
    /// Anything else.
    #[default]
    Other,
    /// 32x32 pixels PNG file icon.
    FileIcon,
    /// Other file icon.
    OtherFileIcon,
    /// Front cover, also used for formats without picture types.
    FrontCover,
    /// Back cover.
    BackCover,
    /// Leaflet page.
    Leaflet,
    /// Label side of the medium.
    Media,
    /// Lead artist or performer.
    LeadArtist,
    /// Artist or performer.
    Artist,
    /// Conductor.
    Conductor,
    /// Band or orchestra.
    Band,
    /// Composer.
    Composer,
    /// Lyricist or text writer.
    Lyricist,
    /// Recording location.
    RecordingLocation,
    /// During the recording.
    DuringRecording,
    /// During a performance.
    DuringPerformance,
    /// Screen capture of a video.
    ScreenCapture,
    /// A bright coloured fish.
    BrightFish,
    /// Illustration.
    Illustration,
    /// Logo of the artist.
    ArtistLogo,
    /// Logo of the publisher or studio.
    PublisherLogo,
}

impl PictureKind {
    /// The kind of an ID3 or FLAC picture type number
    pub(crate) fn from_id(id: u32) -> Self {
        const KINDS: [PictureKind; 21] = [
            PictureKind::Other,
            PictureKind::FileIcon,
            PictureKind::OtherFileIcon,
            PictureKind::FrontCover,
            PictureKind::BackCover,
            PictureKind::Leaflet,
            PictureKind::Media,
            PictureKind::LeadArtist,
            PictureKind::Artist,
            PictureKind::Conductor,
            PictureKind::Band,
            PictureKind::Composer,
            PictureKind::Lyricist,
            PictureKind::RecordingLocation,
            PictureKind::DuringRecording,
            PictureKind::DuringPerformance,
            PictureKind::ScreenCapture,
            PictureKind::BrightFish,
            PictureKind::Illustration,
            PictureKind::ArtistLogo,
            PictureKind::PublisherLogo,
        ];
        KINDS.get(id as usize).copied().unwrap_or_default()
    }
}

/// An embedded picture, still encoded as an image file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// What the picture shows.
    pub kind: PictureKind,
    /// MIME type, detected from the data when possible.
    pub mime: String,
    /// Description, often empty.
    pub description: String,
    /// Bytes of the image file.
    pub data: Vec<u8>,
}

impl Picture {
    pub(crate) fn new(kind: PictureKind, mime: &str, description: String, data: &[u8]) -> Self {
        let mime = match data {
            [0xff, 0xd8, 0xff, ..] => "image/jpeg".to_string(),
            [0x89, b'P', b'N', b'G', ..] => "image/png".to_string(),
            [b'G', b'I', b'F', b'8', ..] => "image/gif".to_string(),
            [b'B', b'M', ..] => "image/bmp".to_string(),
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..,
            ] => "image/webp".to_string(),
            _ if mime.contains('/') => mime.to_ascii_lowercase(),
            _ => "application/octet-stream".to_string(),
        };
        Self {
            kind,
            mime,
            description,
            data: data.to_vec(),
        }
    }

    /// Parse a FLAC picture block, which Ogg files have in their comments
    pub(crate) fn from_flac(data: &[u8]) -> Option<Self> {
        let mut bytes = Bytes(data);
        let kind = PictureKind::from_id(bytes.u32_be()?);
        let mime_len = bytes.u32_be()? as usize;
        let mime = String::from_utf8_lossy(bytes.take(mime_len)?);
        let description_len = bytes.u32_be()? as usize;
        let description = String::from_utf8_lossy(bytes.take(description_len)?);
        bytes.take(16)?; // Width, height, depth and colors
        let len = bytes.u32_be()? as usize;
        Some(Self::new(
            kind,
            &mime,
            description.into_owned(),
            bytes.take(len)?,
        ))
    }
}
