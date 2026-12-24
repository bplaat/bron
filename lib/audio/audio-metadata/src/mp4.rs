/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{Read, Seek};
use std::time::Duration;

use crate::bytes::Bytes;
use crate::picture::{Picture, PictureKind};
use crate::source::Source;
use crate::tags::{Collector, MAX_PICTURE_SIZE, MAX_TEXT_SIZE};
use crate::{Codec, Container, Error, Properties, average_bitrate, genre, sample_duration};

const MAX_TRACKS: usize = 64;
const MAX_CONFIG_SIZE: u64 = 4096;

// MARK: Atoms
#[derive(Clone, Copy)]
struct Atom {
    kind: [u8; 4],
    /// Offset of the contents
    start: u64,
    end: u64,
}

impl Atom {
    const fn len(self) -> u64 {
        self.end - self.start
    }

    /// The same atom without its first bytes
    fn skip(self, len: u64) -> Self {
        Self {
            start: (self.start + len).min(self.end),
            ..self
        }
    }
}

/// Read the atom at the start of a range and move the start after it.
fn next_atom<R: Read + Seek>(
    source: &mut Source<R>,
    range: &mut Atom,
) -> Result<Option<Atom>, Error> {
    if range.len() < 8 {
        return Ok(None);
    }
    let offset = range.start;
    let [s0, s1, s2, s3, kind @ ..] = source.array::<8>(offset)?;
    let (header_size, size) = match u32::from_be_bytes([s0, s1, s2, s3]) {
        0 => (8, range.len()),
        1 if range.len() >= 16 => (16, u64::from_be_bytes(source.array(offset + 8)?)),
        size => (8, u64::from(size)),
    };
    if size < header_size {
        return Ok(None);
    }
    // Atoms of truncated files end too late
    let end = offset.saturating_add(size).min(range.end);
    range.start = end;
    Ok(Some(Atom {
        kind,
        start: offset + header_size,
        end,
    }))
}

/// Find the first atom of a path.
fn find<R: Read + Seek>(
    source: &mut Source<R>,
    mut range: Atom,
    path: &[&[u8; 4]],
) -> Result<Option<Atom>, Error> {
    for kind in path {
        loop {
            match next_atom(source, &mut range)? {
                Some(atom) if atom.kind == **kind => {
                    range = atom;
                    break;
                }
                Some(_) => {}
                None => return Ok(None),
            }
        }
    }
    Ok(Some(range))
}

// MARK: Movie
pub(crate) fn read<R: Read + Seek>(
    source: &mut Source<R>,
    collector: &mut Collector,
) -> Result<Properties, Error> {
    let mut file = Atom {
        kind: *b"file",
        start: 0,
        end: source.len(),
    };
    let mut movie = None;
    let mut media_size = 0;
    while let Some(atom) = next_atom(source, &mut file)? {
        match &atom.kind {
            b"moov" => movie = movie.or(Some(atom)),
            b"mdat" => media_size += atom.len(),
            _ => {}
        }
    }
    let movie = movie.ok_or(Error::Invalid("no moov atom"))?;

    for path in [&[b"udta", b"meta"][..], &[b"meta"]] {
        if let Some(meta) = find(source, movie, path)? {
            // QuickTime leaves out the version
            let is_quicktime = meta.len() >= 8 && source.array::<8>(meta.start)?[4..] == *b"hdlr";
            let meta = meta.skip(if is_quicktime { 0 } else { 4 });
            if let Some(items) = find(source, meta, &[b"ilst"])? {
                read_items(source, items, collector)?;
            }
        }
    }
    read_properties(source, movie, media_size)
}

/// Read the timescale and duration of a movie or media header.
/// Track headers have a track id as timescale and reserved bytes before the duration.
fn read_times<R: Read + Seek>(
    source: &mut Source<R>,
    atom: Option<Atom>,
    reserved: usize,
) -> Result<Option<(u32, u64)>, Error> {
    let Some(atom) = atom else {
        return Ok(None);
    };
    let data = source.bytes(atom.start, atom.len().min(40))?;
    let mut bytes = Bytes(&data);
    let mut parse = || {
        let is_long = bytes.u32_be()? >> 24 == 1;
        bytes.take(if is_long { 16 } else { 8 })?; // Creation and modification time
        let timescale = bytes.u32_be()?;
        bytes.take(reserved)?;
        let duration = if is_long {
            bytes.u64_be()
        } else {
            // All bits are set when the duration is unknown
            bytes.u32_be().map(|duration| {
                if duration == u32::MAX {
                    0
                } else {
                    duration.into()
                }
            })
        }?;
        Some((timescale, duration))
    };
    Ok(parse().filter(|(_, duration)| !matches!(duration, 0 | &u64::MAX)))
}

fn read_properties<R: Read + Seek>(
    source: &mut Source<R>,
    movie: Atom,
    media_size: u64,
) -> Result<Properties, Error> {
    let mut children = movie;
    let mut tracks = Vec::new();
    while let Some(atom) = next_atom(source, &mut children)? {
        if atom.kind == *b"trak" && tracks.len() < MAX_TRACKS {
            tracks.push(atom);
        }
    }
    for track in &tracks {
        let Some(handler) = find(source, *track, &[b"mdia", b"hdlr"])? else {
            continue;
        };
        if handler.len() < 12 || source.array::<12>(handler.start)?[8..] != *b"soun" {
            continue;
        }
        let path: [&[u8; 4]; 4] = [b"mdia", b"minf", b"stbl", b"stsd"];
        let Some(descriptions) = find(source, *track, &path)? else {
            continue;
        };
        let Some(config) = read_config(source, descriptions.skip(8))? else {
            continue;
        };
        let duration = read_duration(source, movie, *track)?;
        let bitrate = Some(config.bitrate).filter(|bitrate| *bitrate > 0);
        return Ok(Properties {
            container: Container::Mp4,
            codec: config.codec,
            duration,
            // With a single track all media data is audio
            bitrate: if tracks.len() == 1 {
                average_bitrate(media_size, duration).or(bitrate)
            } else {
                bitrate
            },
            sample_rate: config.sample_rate,
            channels: config.channels,
        });
    }
    Err(Error::Unsupported)
}

fn read_duration<R: Read + Seek>(
    source: &mut Source<R>,
    movie: Atom,
    track: Atom,
) -> Result<Option<Duration>, Error> {
    let media_header = find(source, track, &[b"mdia", b"mdhd"])?;
    let media = read_times(source, media_header, 0)?
        .and_then(|(timescale, duration)| sample_duration(duration, timescale));

    let movie_header = find(source, movie, &[b"mvhd"])?;
    let Some((timescale, movie_duration)) = read_movie_times(source, movie_header, movie)? else {
        return Ok(media);
    };
    // The track header leaves out what the edit list cuts off, like the encoder delay
    let track_header = find(source, track, &[b"tkhd"])?;
    let presentation = read_times(source, track_header, 4)?
        .and_then(|(_, duration)| sample_duration(duration, timescale));
    Ok(match (media, presentation) {
        (Some(media), Some(presentation)) => Some(media.min(presentation)),
        (media, presentation) => media
            .or(presentation)
            .or_else(|| sample_duration(movie_duration, timescale)),
    })
}

/// Read the timescale and duration of the movie, which fragmented files have in another atom.
fn read_movie_times<R: Read + Seek>(
    source: &mut Source<R>,
    header: Option<Atom>,
    movie: Atom,
) -> Result<Option<(u32, u64)>, Error> {
    let Some(header) = header else {
        return Ok(None);
    };
    if let Some(times) = read_times(source, Some(header), 0)? {
        return Ok(Some(times));
    }
    let Some(extends) = find(source, movie, &[b"mvex", b"mehd"])? else {
        return Ok(None);
    };
    let header = source.bytes(header.start, header.len().min(24))?;
    let extends = source.bytes(extends.start, extends.len().min(12))?;
    let parse = || {
        let mut header = Bytes(&header);
        let is_long = header.u32_be()? >> 24 == 1;
        header.take(if is_long { 16 } else { 8 })?;
        let mut extends = Bytes(&extends);
        let is_long = extends.u32_be()? >> 24 == 1;
        let duration = if is_long {
            extends.u64_be()?
        } else {
            extends.u32_be()?.into()
        };
        Some((header.u32_be()?, duration))
    };
    Ok(parse())
}

// MARK: Sample description
struct Config {
    codec: Codec,
    sample_rate: u32,
    channels: u8,
    /// Zero when unknown
    bitrate: u32,
}

/// Read the first sample description with a supported codec.
fn read_config<R: Read + Seek>(
    source: &mut Source<R>,
    mut descriptions: Atom,
) -> Result<Option<Config>, Error> {
    while let Some(entry) = next_atom(source, &mut descriptions)? {
        if entry.len() < 28 || entry.kind != *b"mp4a" {
            continue;
        }
        let header = source.array::<28>(entry.start)?;
        // QuickTime has longer sample descriptions, with the configuration in a wave atom
        let extra_size = match header[9] {
            1 => 16,
            2 => 36,
            _ => 0,
        };
        let children = entry.skip(28 + extra_size);
        let children = find(source, children, &[b"wave"])?.unwrap_or(children);

        let mut config = Config {
            codec: Codec::Aac,
            sample_rate: u16::from_be_bytes([header[24], header[25]]).into(),
            channels: header[17],
            bitrate: 0,
        };
        let atom = find(source, children, &[b"esds"])?.map(|atom| atom.skip(4));
        let data = match atom {
            Some(atom) => source.bytes(atom.start, atom.len().min(MAX_CONFIG_SIZE))?,
            None => Vec::new(),
        };
        if read_aac_config(&data, &mut config) == Some(false) {
            continue;
        }
        if config.sample_rate > 0 && config.channels > 0 {
            return Ok(Some(config));
        }
    }
    Ok(None)
}

/// Read an elementary stream descriptor and return whether it has AAC audio.
fn read_aac_config(data: &[u8], config: &mut Config) -> Option<bool> {
    const ELEMENTARY_STREAM: u8 = 3;
    const DECODER_CONFIG: u8 = 4;
    const DECODER_SPECIFIC: u8 = 5;

    let mut bytes = Bytes(data);
    while let Some(tag) = bytes.u8() {
        let mut size = 0;
        for _ in 0..4 {
            let byte = bytes.u8()?;
            size = size << 7 | usize::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                break;
            }
        }
        match tag {
            // The other descriptors are inside these, so only skip their own fields
            ELEMENTARY_STREAM => {
                bytes.take(2)?;
                let flags = bytes.u8()?;
                if flags & 0x80 != 0 {
                    bytes.take(2)?;
                }
                if flags & 0x40 != 0 {
                    let url_size = bytes.u8()?;
                    bytes.take(url_size.into())?;
                }
                if flags & 0x20 != 0 {
                    bytes.take(2)?;
                }
            }
            DECODER_CONFIG => {
                // MPEG-4 audio, or one of the MPEG-2 AAC profiles
                if !matches!(bytes.u8()?, 0x40 | 0x66..=0x68) {
                    return Some(false);
                }
                bytes.take(8)?; // Stream type, buffer size and maximum bitrate
                config.bitrate = bytes.u32_be()?;
            }
            DECODER_SPECIFIC => {
                read_audio_specific_config(bytes.take(size)?, config);
                break;
            }
            _ => {
                bytes.take(size)?;
            }
        }
    }
    Some(true)
}

/// Read the output sample rate and channels, which differ from the sample description for HE-AAC.
fn read_audio_specific_config(data: &[u8], config: &mut Config) -> Option<()> {
    const SAMPLE_RATES: [u32; 13] = [
        96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
    ];
    const LOW_COMPLEXITY: u32 = 2;
    const SBR: u32 = 5;
    const PARAMETRIC_STEREO: u32 = 29;
    const SBR_EXTENSION: u32 = 0x2b7;
    const PARAMETRIC_STEREO_EXTENSION: u32 = 0x548;

    let mut offset = 0;
    let mut bits = |count: usize| {
        (0..count).try_fold(0, |value, _| {
            let bit = data.get(offset / 8)? >> (7 - offset % 8) & 1;
            offset += 1;
            Some(value << 1 | u32::from(bit))
        })
    };
    let object_type = bits(5)?;
    let mut sample_rate = |bits: &mut dyn FnMut(usize) -> Option<u32>| {
        config.sample_rate = match bits(4)? {
            15 => bits(24)?,
            index => *SAMPLE_RATES.get(index as usize)?,
        };
        Some(())
    };
    sample_rate(&mut bits)?;
    match bits(4)? {
        channels @ 1..=6 => config.channels = channels as u8,
        7 => config.channels = 8,
        _ => {}
    }
    match object_type {
        SBR | PARAMETRIC_STEREO => {
            sample_rate(&mut bits)?;
            if object_type == PARAMETRIC_STEREO {
                config.channels = 2;
            }
        }
        // Backwards compatible files have the extensions at the end
        LOW_COMPLEXITY => {
            bits(3)?;
            if bits(11)? == SBR_EXTENSION && bits(5)? == SBR && bits(1)? == 1 {
                sample_rate(&mut bits)?;
                if bits(11)? == PARAMETRIC_STEREO_EXTENSION && bits(1)? == 1 {
                    config.channels = 2;
                }
            }
        }
        _ => {}
    }
    Some(())
}

// MARK: Items
fn read_items<R: Read + Seek>(
    source: &mut Source<R>,
    mut items: Atom,
    collector: &mut Collector,
) -> Result<(), Error> {
    while let Some(mut item) = next_atom(source, &mut items)? {
        let is_picture = item.kind == *b"covr";
        // QuickTime items can have a number instead of a name
        let is_unnamed = item.kind[0] == 0;
        if collector.wants_pictures && !is_picture || is_unnamed {
            continue;
        }
        let mut key = item_key(item.kind);
        let mut mean = String::new();
        while let Some(atom) = next_atom(source, &mut item)? {
            match &atom.kind {
                b"data" if atom.len() > 8 && is_picture => {
                    collector.has_picture = true;
                    if collector.wants_pictures && atom.len() - 8 <= MAX_PICTURE_SIZE {
                        let data = source.bytes(atom.start + 8, atom.len() - 8)?;
                        let kind = PictureKind::FrontCover;
                        collector
                            .pictures
                            .push(Picture::new(kind, "", String::new(), &data));
                    }
                }
                b"data" if atom.len() > 8 && atom.len() <= MAX_TEXT_SIZE => {
                    let data = source.bytes(atom.start, atom.len())?;
                    if let Some(value) = item_value(item.kind, &data) {
                        collector.text(&key, &value);
                    }
                }
                b"mean" | b"name" if item.kind == *b"----" && atom.len() <= 4096 => {
                    let atom_text = atom.skip(4);
                    let text = source.bytes(atom_text.start, atom_text.len())?;
                    let text = String::from_utf8_lossy(&text);
                    if atom.kind == *b"mean" {
                        mean = text.into_owned();
                    } else if mean == "com.apple.iTunes" || mean.is_empty() {
                        key = text.into_owned();
                    } else {
                        key = format!("{mean}:{text}");
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Decode the value of a data atom, which starts with its type and locale.
fn item_value(kind: [u8; 4], data: &[u8]) -> Option<String> {
    const UTF8: u32 = 1;
    const UTF16: u32 = 2;

    let mut bytes = Bytes(data);
    let data_type = bytes.u32_be()? & 0xff_ffff;
    bytes.take(4)?;
    let data = bytes.0;
    match &kind {
        b"trkn" | b"disk" => {
            bytes.take(2)?;
            let number = bytes.u16_be()?;
            let total = bytes.u16_be().unwrap_or(0);
            return match (number, total) {
                (0, 0) => None,
                (0, total) => Some(format!("/{total}")),
                (number, 0) => Some(number.to_string()),
                (number, total) => Some(format!("{number}/{total}")),
            };
        }
        // These numbers start at one, unlike those of ID3v1
        b"gnre" => {
            let id = usize::from(bytes.u16_be()?).checked_sub(1)?;
            return genre::from_id(id).map(ToString::to_string);
        }
        _ => {}
    }
    match (data_type, data.len()) {
        (UTF8, _) => Some(String::from_utf8_lossy(data).into_owned()),
        (UTF16, _) => {
            let units = data
                .as_chunks()
                .0
                .iter()
                .map(|unit| u16::from_be_bytes(*unit))
                .collect::<Vec<_>>();
            Some(String::from_utf16_lossy(&units))
        }
        // Untyped freeform values can be text
        (0, _) if kind == *b"----" => str::from_utf8(data)
            .ok()
            .filter(|text| !text.contains(char::is_control))
            .map(ToString::to_string),
        (0 | 21 | 22, 1..=8) => {
            let is_negative = data_type == 21 && data[0] >= 0x80;
            let value = data
                .iter()
                .fold(if is_negative { -1 } else { 0 }, |value: i64, byte| {
                    value << 8 | i64::from(*byte)
                });
            Some(value.to_string())
        }
        _ => None,
    }
}

/// Common names of the items, others keep their atom name
fn item_key(kind: [u8; 4]) -> String {
    let key = match &kind {
        b"\xa9nam" => "TITLE",
        b"\xa9ART" => "ARTIST",
        b"aART" => "ALBUMARTIST",
        b"\xa9alb" => "ALBUM",
        b"\xa9wrt" => "COMPOSER",
        b"\xa9gen" | b"gnre" => "GENRE",
        b"\xa9day" => "DATE",
        b"trkn" => "TRACKNUMBER",
        b"disk" => "DISCNUMBER",
        b"cpil" => "COMPILATION",
        b"rtng" => "ITUNESADVISORY",
        b"tmpo" => "BPM",
        b"\xa9cmt" => "COMMENT",
        b"\xa9lyr" => "LYRICS",
        b"cprt" | b"\xa9cpy" => "COPYRIGHT",
        b"\xa9pub" | b"\xa9lab" => "LABEL",
        b"sonm" => "TITLESORT",
        b"soar" => "ARTISTSORT",
        b"soal" => "ALBUMSORT",
        b"soaa" => "ALBUMARTISTSORT",
        b"soco" => "COMPOSERSORT",
        b"\xa9grp" => "GROUPING",
        b"\xa9too" => "ENCODER",
        b"\xa9wrk" => "WORK",
        b"\xa9mvn" => "MOVEMENTNAME",
        b"\xa9mvi" => "MOVEMENT",
        b"\xa9mvc" => "MOVEMENTTOTAL",
        b"shwm" => "SHOWMOVEMENT",
        b"\xa9con" => "CONDUCTOR",
        b"desc" => "DESCRIPTION",
        b"ldes" => "LONGDESCRIPTION",
        b"pgap" => "GAPLESS",
        b"stik" => "MEDIATYPE",
        _ => return kind.iter().map(|byte| char::from(*byte)).collect(),
    };
    key.to_string()
}
