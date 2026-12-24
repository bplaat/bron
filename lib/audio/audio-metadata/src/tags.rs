/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::mem;

use crate::{Metadata, MusicBrainz, Picture, Properties, ReplayGain, id3};

/// Larger text values are skipped
pub(crate) const MAX_TEXT_SIZE: u64 = 1024 * 1024;
/// Larger pictures are skipped
pub(crate) const MAX_PICTURE_SIZE: u64 = 64 * 1024 * 1024;
const MAX_TAGS: usize = 4096;
const MAX_TOTAL_TEXT_SIZE: usize = 16 * 1024 * 1024;

struct Tag {
    /// Name as written in the file
    key: String,
    /// Canonical name, equal for all spellings of a tag
    name: String,
    /// Emptied when the value is used
    value: String,
}

/// Collects either the text tags or the pictures of a file
pub(crate) struct Collector {
    pub(crate) wants_pictures: bool,
    pub(crate) has_picture: bool,
    pub(crate) pictures: Vec<Picture>,
    tags: Vec<Tag>,
    text_size: usize,
}

impl Collector {
    pub(crate) const fn new(wants_pictures: bool) -> Self {
        Self {
            wants_pictures,
            has_picture: false,
            pictures: Vec::new(),
            tags: Vec::new(),
            text_size: 0,
        }
    }

    pub(crate) fn text(&mut self, key: &str, value: &str) {
        let value = value.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        let size = key.len() + value.len();
        if key.is_empty()
            || value.is_empty()
            || self.tags.len() >= MAX_TAGS
            || self.text_size + size > MAX_TOTAL_TEXT_SIZE
        {
            return;
        }
        self.text_size += size;
        self.tags.push(Tag {
            key: key.to_string(),
            name: canonical_name(key),
            value: value.to_string(),
        });
    }

    /// Add the tags and pictures of a less trusted source that are still missing.
    pub(crate) fn merge(&mut self, other: Self) {
        self.has_picture |= other.has_picture;
        if self.pictures.is_empty() {
            self.pictures = other.pictures;
        }
        let known = self.tags.len();
        for tag in other.tags {
            if !self.tags[..known].iter().any(|own| own.name == tag.name) {
                self.text(&tag.key, &tag.value);
            }
        }
    }

    /// Use the first value of a tag that parses.
    fn parse<T>(&mut self, name: &str, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        self.tags
            .iter_mut()
            .filter(|tag| tag.name == name && !tag.value.is_empty())
            .find_map(|tag| {
                let value = parse(&tag.value)?;
                tag.value.clear();
                Some(value)
            })
    }

    fn first(&mut self, name: &str) -> Option<String> {
        self.parse(name, |value| Some(value.to_string()))
    }

    /// Use all different values of a tag.
    fn all(&mut self, name: &str) -> Vec<String> {
        let mut values = Vec::new();
        for tag in self.tags.iter_mut().filter(|tag| tag.name == name) {
            let value = mem::take(&mut tag.value);
            if !value.is_empty() && !values.contains(&value) {
                values.push(value);
            }
        }
        values
    }

    /// The display name and separate names of an artist tag and its multi-value variant.
    fn artists(&mut self, display: &str, separate: &str) -> (Option<String>, Vec<String>) {
        let names = self.all(display);
        let separate = self.all(separate);
        let artists = if separate.is_empty() {
            names.clone()
        } else {
            separate
        };
        let names = if names.is_empty() { &artists } else { &names };
        let artist = (!names.is_empty()).then(|| names.join(", "));
        (artist, artists)
    }

    fn musicbrainz_ids(&mut self, name: &str) -> Vec<String> {
        self.all(name)
            .iter()
            .flat_map(|value| value.split(['/', ';', ',', ' ']))
            .filter(|id| !id.is_empty())
            .map(ToString::to_string)
            .collect()
    }

    pub(crate) fn into_metadata(mut self, properties: Properties) -> Metadata {
        let (artist, artists) = self.artists("ARTIST", "ARTISTS");
        let (album_artist, album_artists) = self.artists("ALBUMARTIST", "ALBUMARTISTS");
        let (track, track_of) = self.parse("TRACKNUMBER", number_pair).unwrap_or_default();
        let (disc, disc_of) = self.parse("DISCNUMBER", number_pair).unwrap_or_default();
        let date = self
            .first("DATE")
            .or_else(|| self.first("YEAR"))
            .or_else(|| self.first("RELEASEDATE"));
        Metadata {
            container: properties.container,
            codec: properties.codec,
            duration: properties.duration,
            bitrate: properties.bitrate,
            sample_rate: properties.sample_rate,
            channels: properties.channels,
            has_picture: self.has_picture,
            title: self.first("TITLE"),
            artist,
            artists,
            album: self.first("ALBUM"),
            album_artist,
            album_artists,
            composers: self.all("COMPOSER"),
            genres: self.all("GENRE"),
            track,
            track_total: self.parse("TRACKTOTAL", number).or(track_of),
            disc,
            disc_total: self.parse("DISCTOTAL", number).or(disc_of),
            year: date.as_deref().and_then(year),
            date,
            original_date: self.first("ORIGINALDATE"),
            compilation: self.parse("COMPILATION", flag).unwrap_or(false),
            explicit: self.parse("ITUNESADVISORY", advisory),
            bpm: self.parse("BPM", decimal).filter(|bpm| *bpm > 0.0),
            isrc: self.first("ISRC"),
            // The Vorbis specification calls it a description
            comment: self.first("COMMENT").or_else(|| self.first("DESCRIPTION")),
            lyrics: self.first("LYRICS"),
            copyright: self.first("COPYRIGHT"),
            label: self.first("LABEL"),
            title_sort: self.first("TITLESORT"),
            artist_sort: self.first("ARTISTSORT"),
            album_sort: self.first("ALBUMSORT"),
            album_artist_sort: self.first("ALBUMARTISTSORT"),
            composer_sort: self.first("COMPOSERSORT"),
            replay_gain: ReplayGain {
                track_gain: self
                    .parse("REPLAYGAINTRACKGAIN", gain)
                    .or_else(|| self.parse("R128TRACKGAIN", r128_gain)),
                track_peak: self.parse("REPLAYGAINTRACKPEAK", decimal),
                album_gain: self
                    .parse("REPLAYGAINALBUMGAIN", gain)
                    .or_else(|| self.parse("R128ALBUMGAIN", r128_gain)),
                album_peak: self.parse("REPLAYGAINALBUMPEAK", decimal),
            },
            musicbrainz: MusicBrainz {
                recording_id: self.first("MUSICBRAINZTRACKID"),
                track_id: self.first("MUSICBRAINZRELEASETRACKID"),
                release_id: self.first("MUSICBRAINZALBUMID"),
                release_group_id: self.first("MUSICBRAINZRELEASEGROUPID"),
                work_id: self.first("MUSICBRAINZWORKID"),
                artist_ids: self.musicbrainz_ids("MUSICBRAINZARTISTID"),
                release_artist_ids: self.musicbrainz_ids("MUSICBRAINZALBUMARTISTID"),
            },
            extra: self
                .tags
                .into_iter()
                .filter(|tag| !tag.value.is_empty())
                .map(|tag| (tag.key, tag.value))
                .collect(),
        }
    }
}

/// Uppercase name without separators, with the common aliases replaced
fn canonical_name(key: &str) -> String {
    let name = key
        .chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .collect::<String>()
        .to_uppercase();
    // Some programs write ID3 frame ids in other formats
    let alias = match id3::text_key(&name) {
        "TRACK" | "TRACKNUM" => "TRACKNUMBER",
        "TOTALTRACKS" | "TRACKC" => "TRACKTOTAL",
        "DISC" | "DISK" | "DISCNUM" | "DISKNUMBER" => "DISCNUMBER",
        "TOTALDISCS" | "DISCC" | "DISKTOTAL" => "DISCTOTAL",
        "TEMPO" => "BPM",
        "PUBLISHER" | "ORGANIZATION" => "LABEL",
        "UNSYNCEDLYRICS" | "UNSYNCLYRICS" => "LYRICS",
        "ITUNESCOMPILATION" => "COMPILATION",
        name => name,
    };
    alias.to_string()
}

// MARK: Value parsers
fn number(value: &str) -> Option<u32> {
    value.trim().parse().ok()
}

/// Parse `3`, `3/12` or `/12`, where a total of zero is unknown.
fn number_pair(value: &str) -> Option<(Option<u32>, Option<u32>)> {
    let (first, total) = value.split_once('/').unwrap_or((value, ""));
    let part = |text: &str| match text.trim() {
        "" => Some(None),
        text => number(text).map(Some),
    };
    Some((part(first)?, part(total)?.filter(|total| *total > 0)))
}

fn decimal(value: &str) -> Option<f32> {
    value
        .trim()
        .parse()
        .ok()
        .filter(|value: &f32| value.is_finite())
}

fn gain(value: &str) -> Option<f32> {
    let value = value.trim();
    let number = value
        .get(value.len().saturating_sub(2)..)
        .filter(|unit| unit.eq_ignore_ascii_case("db"))
        .map_or(value, |unit| &value[..value.len() - unit.len()]);
    decimal(number)
}

/// Opus gains are Q7.8 fixed point relative to -23 LUFS instead of -18 LUFS
fn r128_gain(value: &str) -> Option<f32> {
    let value: i16 = value.trim().parse().ok()?;
    Some(f32::from(value) / 256.0 + 5.0)
}

fn flag(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" => Some(true),
        "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// iTunes writes 1, or 4 in old files, for explicit and 2 for a clean version
fn advisory(value: &str) -> Option<bool> {
    match value {
        "1" | "4" => Some(true),
        "0" | "2" => Some(false),
        _ => None,
    }
}

/// The first four digits in a row
fn year(date: &str) -> Option<u16> {
    date.split(|c: char| !c.is_ascii_digit())
        .find(|digits| digits.len() >= 4)?
        .get(..4)?
        .parse()
        .ok()
}
