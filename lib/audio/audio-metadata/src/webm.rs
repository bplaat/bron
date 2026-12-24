/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{Read, Seek};
use std::time::Duration;

use crate::picture::{Picture, PictureKind};
use crate::source::Source;
use crate::tags::{Collector, MAX_PICTURE_SIZE, MAX_TEXT_SIZE};
use crate::{Codec, Container, Error, Properties, average_bitrate};

const MAX_SECTIONS: usize = 64;
const MAX_TAG_DEPTH: usize = 4;
/// Block timestamps are 16-bit, so real clusters have far fewer blocks
const MAX_CLUSTER_BLOCKS: usize = 16 * 1024;
const MAX_CLUSTER_CANDIDATES: usize = 16;

/// Element ids of Matroska, with their length marker
mod id {
    pub(super) const DOC_TYPE: u32 = 0x4282;
    pub(super) const SEGMENT: u32 = 0x1853_8067;

    pub(super) const SEEK_HEAD: u32 = 0x114d_9b74;
    pub(super) const SEEK: u32 = 0x4dbb;
    pub(super) const SEEK_ID: u32 = 0x53ab;
    pub(super) const SEEK_POSITION: u32 = 0x53ac;

    pub(super) const INFO: u32 = 0x1549_a966;
    pub(super) const TIMESTAMP_SCALE: u32 = 0x2a_d7b1;
    pub(super) const DURATION: u32 = 0x4489;
    pub(super) const TITLE: u32 = 0x7ba9;

    pub(super) const TRACKS: u32 = 0x1654_ae6b;
    pub(super) const TRACK_ENTRY: u32 = 0xae;
    pub(super) const TRACK_UID: u32 = 0x73c5;
    pub(super) const TRACK_TYPE: u32 = 0x83;
    pub(super) const CODEC_ID: u32 = 0x86;
    pub(super) const AUDIO: u32 = 0xe1;
    pub(super) const SAMPLING_FREQUENCY: u32 = 0xb5;
    pub(super) const CHANNELS: u32 = 0x9f;

    pub(super) const CLUSTER: u32 = 0x1f43_b675;
    pub(super) const TIMESTAMP: u32 = 0xe7;
    pub(super) const SIMPLE_BLOCK: u32 = 0xa3;
    pub(super) const BLOCK_GROUP: u32 = 0xa0;
    pub(super) const BLOCK: u32 = 0xa1;

    pub(super) const CUES: u32 = 0x1c53_bb6b;
    pub(super) const CHAPTERS: u32 = 0x1043_a770;

    pub(super) const TAGS: u32 = 0x1254_c367;
    pub(super) const TAG: u32 = 0x7373;
    pub(super) const TARGETS: u32 = 0x63c0;
    pub(super) const TARGET_TYPE_VALUE: u32 = 0x68ca;
    pub(super) const TAG_TRACK_UID: u32 = 0x63c5;
    pub(super) const TAG_EDITION_UID: u32 = 0x63c9;
    pub(super) const TAG_CHAPTER_UID: u32 = 0x63c4;
    pub(super) const TAG_ATTACHMENT_UID: u32 = 0x63c6;
    pub(super) const SIMPLE_TAG: u32 = 0x67c8;
    pub(super) const TAG_NAME: u32 = 0x45a3;
    pub(super) const TAG_STRING: u32 = 0x4487;

    pub(super) const ATTACHMENTS: u32 = 0x1941_a469;
    pub(super) const ATTACHED_FILE: u32 = 0x61a7;
    pub(super) const FILE_DESCRIPTION: u32 = 0x467e;
    pub(super) const FILE_NAME: u32 = 0x466e;
    pub(super) const FILE_MIME: u32 = 0x4660;
    pub(super) const FILE_DATA: u32 = 0x465c;
}

// MARK: Elements
#[derive(Clone, Copy)]
struct Element {
    id: u32,
    /// Offset of the header
    offset: u64,
    /// Offset of the contents
    start: u64,
    end: u64,
    /// Live recordings don't know the size of clusters, the end is that of the parent then
    is_endless: bool,
}

impl Element {
    const fn len(self) -> u64 {
        self.end - self.start
    }
}

/// Read the element at the start of a range and move the start after it.
fn next_element<R: Read + Seek>(
    source: &mut Source<R>,
    range: &mut Element,
) -> Result<Option<Element>, Error> {
    let mut header = [0; 12];
    let header_len = range.len().min(12) as usize;
    let header = &mut header[..header_len];
    source.read_at(range.start, header)?;
    let Some((id, size, header_size)) = parse_header(header) else {
        return Ok(None);
    };
    let offset = range.start;
    let start = offset + header_size;
    // Elements of truncated files end too late
    let end = size.map_or(range.end, |size| start.saturating_add(size).min(range.end));
    range.start = end;
    Ok(Some(Element {
        id,
        offset,
        start,
        end,
        is_endless: size.is_none(),
    }))
}

/// Parse the id, size and header size of an element, without a size when it is unknown.
fn parse_header(bytes: &[u8]) -> Option<(u32, Option<u64>, u64)> {
    let number = |bytes: &[u8]| {
        bytes
            .iter()
            .fold(0, |value, byte| value << 8 | u64::from(*byte))
    };
    // The leading zeros tell the number of bytes
    let id_len = bytes.first()?.leading_zeros() as usize + 1;
    if id_len > 4 {
        return None;
    }
    let (id, rest) = bytes.split_at_checked(id_len)?;
    let size_len = rest.first()?.leading_zeros() as usize + 1;
    let mask = (1u64 << (7 * size_len)) - 1;
    let size = number(rest.get(..size_len)?) & mask;
    Some((
        number(id) as u32,
        (size != mask).then_some(size),
        (id_len + size_len) as u64,
    ))
}

fn read_number<R: Read + Seek>(source: &mut Source<R>, element: Element) -> Result<u64, Error> {
    let bytes = source.bytes(element.start, element.len().min(8))?;
    Ok(bytes
        .iter()
        .fold(0, |value, byte| value << 8 | u64::from(*byte)))
}

fn read_float<R: Read + Seek>(source: &mut Source<R>, element: Element) -> Result<f64, Error> {
    Ok(match element.len() {
        4 => f32::from_be_bytes(source.array(element.start)?).into(),
        8 => f64::from_be_bytes(source.array(element.start)?),
        _ => 0.0,
    })
}

/// Read text, which is empty when it is too large.
fn read_text<R: Read + Seek>(source: &mut Source<R>, element: Element) -> Result<String, Error> {
    if element.len() > MAX_TEXT_SIZE {
        return Ok(String::new());
    }
    let bytes = source.bytes(element.start, element.len())?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_end_matches('\0').to_string())
}

// MARK: Layout
/// Where the parts of the segment are
#[derive(Default)]
struct Layout {
    info: Option<Element>,
    tracks: Option<Element>,
    tags: Vec<Element>,
    attachments: Vec<Element>,
    /// Ids and offsets from the seek heads
    seeks: Vec<(u32, u64)>,
    first_cluster: Option<Element>,
    last_cluster: Option<Element>,
    /// Offset of the first part after the clusters
    media_end: Option<u64>,
}

impl Layout {
    fn read<R: Read + Seek>(source: &mut Source<R>, segment: Element) -> Result<Self, Error> {
        let mut layout = Self::default();
        let mut has_seek_head = false;
        let mut range = segment;
        while let Some(element) = next_element(source, &mut range)? {
            if element.id != id::CLUSTER {
                if layout.first_cluster.is_some() {
                    layout.media_end.get_or_insert(element.offset);
                }
                has_seek_head |= element.id == id::SEEK_HEAD;
                layout.add(source, segment, element)?;
                continue;
            }
            layout.first_cluster.get_or_insert(element);
            // Long files have many clusters, so skip them all when possible
            if has_seek_head {
                break;
            }
            layout.last_cluster = Some(element);
            if element.is_endless {
                let Some(last) = find_last_cluster(source, element.offset, segment.end)? else {
                    break;
                };
                layout.last_cluster = Some(last);
                range.start = read_cluster(source, last)?.end;
            }
        }

        // Seek heads can point to other seek heads
        let mut index = 0;
        while let Some((id, offset)) = layout.seeks.get(index).copied() {
            index += 1;
            if layout
                .first_cluster
                .is_some_and(|cluster| offset > cluster.offset)
            {
                let end = layout.media_end.unwrap_or(offset);
                layout.media_end = Some(end.min(offset));
            }
            if id != id::CUES {
                let mut range = Element {
                    start: offset,
                    ..segment
                };
                if let Some(element) = next_element(source, &mut range)?
                    && element.id == id
                {
                    layout.add(source, segment, element)?;
                }
            }
        }
        Ok(layout)
    }

    fn add<R: Read + Seek>(
        &mut self,
        source: &mut Source<R>,
        segment: Element,
        mut element: Element,
    ) -> Result<(), Error> {
        let sections = match element.id {
            id::INFO => {
                self.info.get_or_insert(element);
                return Ok(());
            }
            id::TRACKS => {
                self.tracks.get_or_insert(element);
                return Ok(());
            }
            id::SEEK_HEAD => {
                while let Some(mut seek) = next_element(source, &mut element)? {
                    if seek.id != id::SEEK || self.seeks.len() >= MAX_SECTIONS {
                        continue;
                    }
                    let (mut id, mut position) = (0, 0);
                    while let Some(child) = next_element(source, &mut seek)? {
                        match child.id {
                            id::SEEK_ID => id = read_number(source, child)?,
                            id::SEEK_POSITION => position = read_number(source, child)?,
                            _ => {}
                        }
                    }
                    let offset = segment.start.saturating_add(position);
                    let seek = (id as u32, offset);
                    if offset < segment.end && !self.seeks.contains(&seek) {
                        self.seeks.push(seek);
                    }
                }
                return Ok(());
            }
            id::TAGS => &mut self.tags,
            id::ATTACHMENTS => &mut self.attachments,
            _ => return Ok(()),
        };
        // The seek head points to parts that are already found
        if sections.len() < MAX_SECTIONS
            && !sections.iter().any(|other| other.offset == element.offset)
        {
            sections.push(element);
        }
        Ok(())
    }
}

// MARK: Clusters
struct Cluster {
    end: u64,
    /// Timestamp of the last block, when this is a valid cluster
    last_timestamp: Option<u64>,
}

fn read_cluster<R: Read + Seek>(
    source: &mut Source<R>,
    cluster: Element,
) -> Result<Cluster, Error> {
    let mut range = cluster;
    let mut start = None;
    let mut last_block = 0;
    for _ in 0..MAX_CLUSTER_BLOCKS {
        let offset = range.start;
        let Some(mut element) = next_element(source, &mut range)? else {
            break;
        };
        match element.id {
            id::TIMESTAMP => start = Some(read_number(source, element)?),
            id::SIMPLE_BLOCK => last_block = last_block.max(read_block_time(source, element)?),
            id::BLOCK_GROUP => {
                while let Some(child) = next_element(source, &mut element)? {
                    if child.id == id::BLOCK {
                        last_block = last_block.max(read_block_time(source, child)?);
                    }
                }
            }
            // A cluster of unknown size ends at the next part of the segment
            id::CLUSTER
            | id::CUES
            | id::TAGS
            | id::ATTACHMENTS
            | id::CHAPTERS
            | id::SEEK_HEAD
            | id::INFO
            | id::TRACKS
                if cluster.is_endless =>
            {
                range.start = offset;
                break;
            }
            _ => {}
        }
    }
    Ok(Cluster {
        end: if cluster.is_endless {
            range.start
        } else {
            cluster.end
        },
        last_timestamp: start.map(|start| start.saturating_add(last_block)),
    })
}

/// Read the time of a block since the start of its cluster.
fn read_block_time<R: Read + Seek>(source: &mut Source<R>, block: Element) -> Result<u64, Error> {
    if block.len() < 4 {
        return Ok(0);
    }
    let header = source.bytes(block.start, block.len().min(10))?;
    // A track number of one or more bytes comes first
    let offset = header[0].leading_zeros() as usize + 1;
    let time = match header.get(offset..offset + 2) {
        Some(&[high, low]) => i16::from_be_bytes([high, low]),
        _ => 0,
    };
    Ok(u64::try_from(time).unwrap_or(0))
}

fn find_last_cluster<R: Read + Seek>(
    source: &mut Source<R>,
    start: u64,
    end: u64,
) -> Result<Option<Element>, Error> {
    let mut candidates = 0;
    source.find_last(start, end, 4, |source, offset, bytes| {
        if bytes != id::CLUSTER.to_be_bytes() || candidates == MAX_CLUSTER_CANDIDATES {
            return Ok(None);
        }
        candidates += 1;
        let mut range = Element {
            id: id::SEGMENT,
            offset,
            start: offset,
            end,
            is_endless: false,
        };
        let Some(cluster) = next_element(source, &mut range)? else {
            return Ok(None);
        };
        // The bytes of the id can also be audio
        let is_valid = read_cluster(source, cluster)?.last_timestamp.is_some();
        Ok(is_valid.then_some(cluster))
    })
}

// MARK: Segment
pub(crate) fn read<R: Read + Seek>(
    source: &mut Source<R>,
    collector: &mut Collector,
) -> Result<Properties, Error> {
    let mut file = Element {
        id: 0,
        offset: 0,
        start: 0,
        end: source.len(),
        is_endless: false,
    };
    let Some(mut header) = next_element(source, &mut file)? else {
        return Err(Error::Unsupported);
    };
    let mut is_supported = false;
    while let Some(element) = next_element(source, &mut header)? {
        if element.id == id::DOC_TYPE {
            let doc_type = read_text(source, element)?;
            is_supported = matches!(doc_type.as_str(), "webm" | "matroska");
        }
    }
    if !is_supported {
        return Err(Error::Unsupported);
    }
    let segment = loop {
        match next_element(source, &mut file)? {
            Some(element) if element.id == id::SEGMENT => break element,
            Some(_) => {}
            None => return Err(Error::Invalid("no WebM segment")),
        }
    };

    let layout = Layout::read(source, segment)?;
    let tracks = layout.tracks.ok_or(Error::Invalid("no WebM tracks"))?;
    let track = read_tracks(source, tracks)?;

    // Less specific values for when the tags don't have them
    let mut fallback = Collector::new(collector.wants_pictures);
    let duration = read_info(source, &layout, segment, &mut fallback)?;
    if collector.wants_pictures {
        for attachments in &layout.attachments {
            read_attachments(source, *attachments, collector)?;
        }
    } else {
        for tags in &layout.tags {
            read_tags(source, *tags, track.uid, collector, &mut fallback)?;
        }
        collector.merge(fallback);
        for attachments in &layout.attachments {
            read_attachments(source, *attachments, collector)?;
        }
    }

    let media_end = layout.media_end.unwrap_or(segment.end);
    let media_size = layout
        .first_cluster
        .map_or(0, |cluster| media_end.saturating_sub(cluster.offset));
    Ok(Properties {
        container: Container::WebM,
        codec: track.codec,
        duration,
        bitrate: average_bitrate(media_size, duration).filter(|bitrate| *bitrate > 0),
        sample_rate: track.sample_rate,
        channels: track.channels,
    })
}

/// Read the title and duration.
fn read_info<R: Read + Seek>(
    source: &mut Source<R>,
    layout: &Layout,
    segment: Element,
    collector: &mut Collector,
) -> Result<Option<Duration>, Error> {
    let mut scale = 1_000_000;
    let mut duration = 0.0;
    if let Some(mut info) = layout.info {
        while let Some(element) = next_element(source, &mut info)? {
            match element.id {
                id::TIMESTAMP_SCALE => scale = read_number(source, element)?,
                id::DURATION => duration = read_float(source, element)?,
                id::TITLE => collector.text("TITLE", &read_text(source, element)?),
                _ => {}
            }
        }
    }
    if duration > 0.0 {
        let seconds = duration * scale as f64 / 1e9;
        return Ok(Duration::try_from_secs_f64(seconds).ok());
    }

    // Live recordings have no duration, use the time of the last block
    let last_cluster = match (layout.last_cluster, layout.first_cluster) {
        (Some(cluster), _) => Some(cluster),
        (None, Some(first)) => {
            let end = layout.media_end.unwrap_or(segment.end);
            find_last_cluster(source, first.offset, end)?
        }
        (None, None) => None,
    };
    let Some(cluster) = last_cluster else {
        return Ok(None);
    };
    Ok(read_cluster(source, cluster)?
        .last_timestamp
        .filter(|timestamp| *timestamp > 0)
        .map(|timestamp| Duration::from_nanos(timestamp.saturating_mul(scale))))
}

// MARK: Tracks
struct Track {
    uid: u64,
    codec: Codec,
    sample_rate: u32,
    channels: u8,
}

/// Read the first supported audio track of a file without video.
fn read_tracks<R: Read + Seek>(
    source: &mut Source<R>,
    mut tracks: Element,
) -> Result<Track, Error> {
    const VIDEO: u64 = 1;
    const AUDIO: u64 = 2;

    let mut audio_track = None;
    while let Some(mut entry) = next_element(source, &mut tracks)? {
        if entry.id != id::TRACK_ENTRY {
            continue;
        }
        let (mut uid, mut kind, mut codec) = (0, 0, String::new());
        let (mut sample_rate, mut channels) = (8000.0, 1);
        while let Some(mut element) = next_element(source, &mut entry)? {
            match element.id {
                id::TRACK_UID => uid = read_number(source, element)?,
                id::TRACK_TYPE => kind = read_number(source, element)?,
                id::CODEC_ID => codec = read_text(source, element)?,
                id::AUDIO => {
                    while let Some(element) = next_element(source, &mut element)? {
                        match element.id {
                            id::SAMPLING_FREQUENCY => sample_rate = read_float(source, element)?,
                            id::CHANNELS => channels = read_number(source, element)?,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        // Covers are attachments, so this is a real video
        if kind == VIDEO {
            return Err(Error::Unsupported);
        }
        let (codec, sample_rate) = match codec.as_str() {
            "A_OPUS" => (Codec::Opus, 48000),
            "A_VORBIS" => (Codec::Vorbis, sample_rate as u32),
            _ => continue,
        };
        if kind == AUDIO && sample_rate > 0 && channels > 0 && audio_track.is_none() {
            audio_track = Some(Track {
                uid,
                codec,
                sample_rate,
                channels: u8::try_from(channels).unwrap_or(u8::MAX),
            });
        }
    }
    audio_track.ok_or(Error::Unsupported)
}

// MARK: Tags
fn read_tags<R: Read + Seek>(
    source: &mut Source<R>,
    mut tags: Element,
    track_uid: u64,
    collector: &mut Collector,
    fallback: &mut Collector,
) -> Result<(), Error> {
    while let Some(tag) = next_element(source, &mut tags)? {
        if tag.id != id::TAG {
            continue;
        }
        let mut level = None;
        let mut is_other = false;
        let mut children = tag;
        while let Some(mut targets) = next_element(source, &mut children)? {
            if targets.id != id::TARGETS {
                continue;
            }
            while let Some(element) = next_element(source, &mut targets)? {
                let value = read_number(source, element)?;
                match element.id {
                    id::TARGET_TYPE_VALUE => level = Some(value),
                    id::TAG_TRACK_UID => is_other |= value != 0 && value != track_uid,
                    // Without an uid the tag is about all of them
                    id::TAG_EDITION_UID | id::TAG_CHAPTER_UID | id::TAG_ATTACHMENT_UID => {
                        is_other |= value != 0;
                    }
                    _ => {}
                }
            }
        }
        if !is_other {
            read_simple_tags(source, tag, level, None, collector, fallback)?;
        }
    }
    Ok(())
}

/// Read the simple tags inside a tag, or inside the simple tag at the given path.
fn read_simple_tags<R: Read + Seek>(
    source: &mut Source<R>,
    mut parent: Element,
    level: Option<u64>,
    path: Option<(&str, usize)>,
    collector: &mut Collector,
    fallback: &mut Collector,
) -> Result<(), Error> {
    while let Some(tag) = next_element(source, &mut parent)? {
        if tag.id != id::SIMPLE_TAG {
            continue;
        }
        let (mut name, mut value) = (String::new(), String::new());
        let mut children = tag;
        while let Some(element) = next_element(source, &mut children)? {
            match element.id {
                id::TAG_NAME => name = read_text(source, element)?,
                id::TAG_STRING => value = read_text(source, element)?,
                _ => {}
            }
        }
        let key = match path {
            None => tag_key(level, &name),
            Some((parent, _)) if name.eq_ignore_ascii_case("SORT_WITH") => format!("{parent}SORT"),
            Some((parent, _)) => format!("{parent}/{name}"),
        };
        collector.text(&key, &value);
        // Values of an album are also those of its tracks
        if key == "ALBUMARTIST" {
            fallback.text("ARTIST", &value);
        }
        let depth = path.map_or(0, |(_, depth)| depth) + 1;
        if depth < MAX_TAG_DEPTH {
            read_simple_tags(source, tag, level, Some((&key, depth)), collector, fallback)?;
        }
    }
    Ok(())
}

/// Common name of a tag, where the target level tells what names like TITLE are about.
/// Most programs write no level and mean the file.
fn tag_key(level: Option<u64>, name: &str) -> String {
    let key = match (level, name.to_ascii_uppercase().as_str()) {
        (_, "DATE_RELEASED") => "DATE",
        (Some(60), "TOTAL_PARTS") => "DISCTOTAL",
        (Some(70..), _) => return format!("COLLECTION:{name}"),
        (Some(60..), _) => return format!("EDITION:{name}"),
        (Some(..30), _) => return format!("SUBTRACK:{name}"),
        (Some(50..), "TITLE") => "ALBUM",
        (Some(50..), "ARTIST") => "ALBUMARTIST",
        (Some(50..), "REPLAYGAIN_GAIN") => "REPLAYGAIN_ALBUM_GAIN",
        (Some(50..), "REPLAYGAIN_PEAK") => "REPLAYGAIN_ALBUM_PEAK",
        (Some(40..), "PART_NUMBER") => "DISCNUMBER",
        (Some(40..), "TITLE") => "DISCSUBTITLE",
        (_, "PART_NUMBER") => "TRACKNUMBER",
        (_, "TOTAL_PARTS") => "TRACKTOTAL",
        (_, "REPLAYGAIN_GAIN") => "REPLAYGAIN_TRACK_GAIN",
        (_, "REPLAYGAIN_PEAK") => "REPLAYGAIN_TRACK_PEAK",
        _ => name,
    };
    key.to_string()
}

// MARK: Attachments
fn read_attachments<R: Read + Seek>(
    source: &mut Source<R>,
    mut attachments: Element,
    collector: &mut Collector,
) -> Result<(), Error> {
    while let Some(mut file) = next_element(source, &mut attachments)? {
        if file.id != id::ATTACHED_FILE {
            continue;
        }
        let (mut name, mut mime, mut description) = (String::new(), String::new(), String::new());
        let mut data = None;
        while let Some(element) = next_element(source, &mut file)? {
            match element.id {
                id::FILE_NAME => name = read_text(source, element)?,
                id::FILE_MIME => mime = read_text(source, element)?,
                id::FILE_DESCRIPTION => description = read_text(source, element)?,
                id::FILE_DATA => data = Some(element),
                _ => {}
            }
        }
        // Fonts and other files can also be attached
        let Some(data) = data.filter(|data| data.len() > 0 && mime.starts_with("image/")) else {
            continue;
        };
        collector.has_picture = true;
        if collector.wants_pictures && data.len() <= MAX_PICTURE_SIZE {
            let data = source.bytes(data.start, data.len())?;
            let kind = if name.to_ascii_lowercase().starts_with("cover") {
                PictureKind::FrontCover
            } else {
                PictureKind::Other
            };
            collector
                .pictures
                .push(Picture::new(kind, &mime, description, &data));
        }
    }
    Ok(())
}
