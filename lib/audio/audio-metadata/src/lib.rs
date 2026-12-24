/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::fmt::{self, Display, Formatter};
use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::Path;
use std::time::Duration;

use crate::source::Source;
use crate::tags::Collector;

mod ape;
mod bytes;
mod genre;
mod id3;
mod mp3;
mod mp4;
mod ogg;
mod picture;
mod source;
mod tags;
mod webm;

pub use picture::{Picture, PictureKind};

// MARK: Error
/// Why the metadata of a file can't be read.
#[derive(Debug)]
pub enum Error {
    /// Reading the file failed.
    Io(io::Error),
    /// The file isn't in a supported format.
    Unsupported,
    /// The file is damaged beyond reading.
    Invalid(&'static str),
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "can't read audio file: {error}"),
            Self::Unsupported => f.write_str("unsupported audio format"),
            Self::Invalid(reason) => write!(f, "invalid audio file: {reason}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

// MARK: Format
/// The file format around the audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Container {
    /// Bare MP3 frames.
    Mp3,
    /// MP4, usually with the extension m4a.
    Mp4,
    /// Ogg.
    Ogg,
    /// WebM, or Matroska with the audio codecs of WebM.
    WebM,
}

impl Container {
    /// MIME type of the file.
    pub const fn mime(self) -> &'static str {
        match self {
            Self::Mp3 => "audio/mpeg",
            Self::Mp4 => "audio/mp4",
            Self::Ogg => "audio/ogg",
            Self::WebM => "audio/webm",
        }
    }
}

/// The codec of the audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Codec {
    /// MPEG-1, 2 or 2.5 layer III.
    Mp3,
    /// AAC.
    Aac,
    /// Vorbis.
    Vorbis,
    /// Opus.
    Opus,
}

impl Codec {
    /// Lowercase name of the codec.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Aac => "aac",
            Self::Vorbis => "vorbis",
            Self::Opus => "opus",
        }
    }
}

// MARK: Metadata
/// Everything a music file tells about itself, except its pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct Metadata {
    /// File format, which has the MIME type.
    pub container: Container,
    /// Audio codec.
    pub codec: Codec,
    /// Playing time, when the file tells it.
    pub duration: Option<Duration>,
    /// Average audio bitrate in bits per second.
    pub bitrate: Option<u32>,
    /// Samples per second, always 48000 for Opus.
    pub sample_rate: u32,
    /// Number of audio channels.
    pub channels: u8,
    /// Whether `read_pictures` finds an embedded picture.
    pub has_picture: bool,

    /// Track title.
    pub title: Option<String>,
    /// Track artist as it should be displayed.
    pub artist: Option<String>,
    /// Separate track artists, one display artist when the file doesn't separate them.
    pub artists: Vec<String>,
    /// Album title.
    pub album: Option<String>,
    /// Album artist as it should be displayed.
    pub album_artist: Option<String>,
    /// Separate album artists.
    pub album_artists: Vec<String>,
    /// Composers.
    pub composers: Vec<String>,
    /// Genres, with ID3 genre numbers replaced by their names.
    pub genres: Vec<String>,
    /// Track number.
    pub track: Option<u32>,
    /// Number of tracks on the disc.
    pub track_total: Option<u32>,
    /// Disc number.
    pub disc: Option<u32>,
    /// Number of discs.
    pub disc_total: Option<u32>,
    /// Release date as written, usually a year or an ISO 8601 date.
    pub date: Option<String>,
    /// Year of `date`.
    pub year: Option<u16>,
    /// Date of the original release as written.
    pub original_date: Option<String>,
    /// Whether the album is a compilation of various artists.
    pub compilation: bool,
    /// Whether the lyrics are explicit, when the file tells it.
    pub explicit: Option<bool>,
    /// Beats per minute.
    pub bpm: Option<f32>,
    /// International Standard Recording Code.
    pub isrc: Option<String>,
    /// Comment.
    pub comment: Option<String>,
    /// Lyrics.
    pub lyrics: Option<String>,
    /// Copyright notice.
    pub copyright: Option<String>,
    /// Record label.
    pub label: Option<String>,
    /// Title to sort by.
    pub title_sort: Option<String>,
    /// Artist to sort by.
    pub artist_sort: Option<String>,
    /// Album to sort by.
    pub album_sort: Option<String>,
    /// Album artist to sort by.
    pub album_artist_sort: Option<String>,
    /// Composer to sort by.
    pub composer_sort: Option<String>,
    /// Loudness normalization.
    pub replay_gain: ReplayGain,
    /// MusicBrainz identifiers.
    pub musicbrainz: MusicBrainz,
    /// All other text tags as name and value in file order, names can repeat.
    pub extra: Vec<(String, String)>,
}

/// ReplayGain 2.0 values, relative to -18 LUFS.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplayGain {
    /// Track gain in dB.
    pub track_gain: Option<f32>,
    /// Track peak, where 1.0 is full scale.
    pub track_peak: Option<f32>,
    /// Album gain in dB.
    pub album_gain: Option<f32>,
    /// Album peak, where 1.0 is full scale.
    pub album_peak: Option<f32>,
}

/// MusicBrainz identifiers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MusicBrainz {
    /// Recording, which most formats call the track id.
    pub recording_id: Option<String>,
    /// Track on the release, also known as the release track id.
    pub track_id: Option<String>,
    /// Release, also known as the album id.
    pub release_id: Option<String>,
    /// Release group.
    pub release_group_id: Option<String>,
    /// Work.
    pub work_id: Option<String>,
    /// Track artists.
    pub artist_ids: Vec<String>,
    /// Release artists.
    pub release_artist_ids: Vec<String>,
}

/// Technical properties of the audio stream
struct Properties {
    container: Container,
    codec: Codec,
    duration: Option<Duration>,
    bitrate: Option<u32>,
    sample_rate: u32,
    channels: u8,
}

// MARK: Reading
/// Read the metadata of a file.
pub fn read(path: impl AsRef<Path>) -> Result<Metadata, Error> {
    read_from(File::open(path)?)
}

/// Read metadata from any seekable reader, which doesn't have to be buffered.
pub fn read_from(reader: impl Read + Seek) -> Result<Metadata, Error> {
    let mut collector = Collector::new(false);
    let properties = collect(reader, &mut collector)?;
    Ok(collector.into_metadata(properties))
}

/// Read the pictures embedded in a file.
pub fn read_pictures(path: impl AsRef<Path>) -> Result<Vec<Picture>, Error> {
    read_pictures_from(File::open(path)?)
}

/// Read embedded pictures from any seekable reader, which doesn't have to be buffered.
pub fn read_pictures_from(reader: impl Read + Seek) -> Result<Vec<Picture>, Error> {
    let mut collector = Collector::new(true);
    collect(reader, &mut collector)?;
    Ok(collector.pictures)
}

fn collect(reader: impl Read + Seek, collector: &mut Collector) -> Result<Properties, Error> {
    let mut source = Source::new(reader)?;
    let Ok(start) = source.array::<8>(0) else {
        return Err(Error::Unsupported);
    };
    match &start {
        [b'O', b'g', b'g', b'S', ..] => ogg::read(&mut source, collector),
        [0x1a, 0x45, 0xdf, 0xa3, ..] => webm::read(&mut source, collector),
        [_, _, _, _, b'f', b't', b'y', b'p'] | [_, _, _, _, b'm', b'o', b'o', b'v'] => {
            mp4::read(&mut source, collector)
        }
        _ => mp3::read(&mut source, collector),
    }
}

/// Playing time of a number of samples
fn sample_duration(samples: u64, sample_rate: u32) -> Option<Duration> {
    let rate = u64::from(sample_rate);
    let nanos = (samples.checked_rem(rate)? * 1_000_000_000 / rate) as u32;
    Some(Duration::new(samples / rate, nanos))
}

/// Average bits per second of a number of bytes
fn average_bitrate(bytes: u64, duration: Option<Duration>) -> Option<u32> {
    let seconds = duration?.as_secs_f64();
    (seconds > 0.0).then(|| (bytes as f64 * 8.0 / seconds).round() as u32)
}
