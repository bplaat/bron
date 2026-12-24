/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{Read, Seek};
use std::time::Duration;

use crate::source::Source;
use crate::tags::Collector;
use crate::{Codec, Container, Error, Properties, ape, average_bitrate, id3, sample_duration};

const MAX_ID3V2_TAGS: usize = 8;

pub(crate) fn read<R: Read + Seek>(
    source: &mut Source<R>,
    collector: &mut Collector,
) -> Result<Properties, Error> {
    let mut start = 0;
    for _ in 0..MAX_ID3V2_TAGS {
        let mut tag = Collector::new(collector.wants_pictures);
        let Some(end) = id3::read_v2(source, start, &mut tag)? else {
            break;
        };
        collector.merge(tag);
        start = end;
    }

    let mut end = source.len();
    let mut id3v1 = Collector::new(collector.wants_pictures);
    if id3::read_v1(source, &mut id3v1)? {
        end -= 128;
    }
    let mut ape = Collector::new(collector.wants_pictures);
    if let Some(ape_start) = ape::read(source, end, &mut ape)? {
        end = ape_start;
    }
    collector.merge(ape);
    collector.merge(id3v1);

    read_properties(source, start, end)
}

// MARK: Frame header
#[derive(Clone, Copy)]
struct FrameHeader {
    is_mpeg1: bool,
    bitrate: u32,
    sample_rate: u32,
    channels: u8,
    /// Size of the frame in bytes
    size: usize,
}

impl FrameHeader {
    /// Parse a MPEG layer III frame header.
    fn parse(bytes: &[u8]) -> Option<Self> {
        const MPEG1_KBPS: [u32; 14] = [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ];
        const MPEG2_KBPS: [u32; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

        let [0xff, version, rates, mode] = *bytes.get(..4)? else {
            return None;
        };
        if version & 0xe6 != 0xe2 {
            return None;
        }
        // MPEG 2 and 2.5 halve the sample rate each
        let (is_mpeg1, divider) = match version >> 3 & 3 {
            0 => (false, 4),
            2 => (false, 2),
            3 => (true, 1),
            _ => return None,
        };
        let kbps = if is_mpeg1 { MPEG1_KBPS } else { MPEG2_KBPS };
        let bitrate = kbps.get(usize::from(rates >> 4).checked_sub(1)?)? * 1000;
        let sample_rate = [44100, 48000, 32000].get(usize::from(rates >> 2 & 3))? / divider;
        let padding = u32::from(rates >> 1 & 1);
        let header = Self {
            is_mpeg1,
            bitrate,
            sample_rate,
            channels: if mode >> 6 == 3 { 1 } else { 2 },
            size: 0,
        };
        let size = header.samples() / 8 * bitrate / sample_rate + padding;
        Some(Self {
            size: size as usize,
            ..header
        })
    }

    /// Samples in each frame
    const fn samples(self) -> u32 {
        if self.is_mpeg1 { 1152 } else { 576 }
    }
}

/// Find the first frame that is followed by similar frames.
fn find_frame(data: &[u8], is_complete: bool) -> Option<(usize, FrameHeader)> {
    (0..data.len()).find_map(|start| {
        let first = FrameHeader::parse(&data[start..])?;
        let mut offset = start + first.size;
        for followers in 0..2 {
            if offset + 4 > data.len() {
                // A single frame is only trusted right at the start
                return (is_complete && (followers > 0 || start == 0)).then_some((start, first));
            }
            let next = FrameHeader::parse(&data[offset..])?;
            if next.is_mpeg1 != first.is_mpeg1 || next.sample_rate != first.sample_rate {
                return None;
            }
            offset += next.size;
        }
        Some((start, first))
    })
}

// MARK: Properties
fn read_properties<R: Read + Seek>(
    source: &mut Source<R>,
    start: u64,
    end: u64,
) -> Result<Properties, Error> {
    let available = end.saturating_sub(start);
    // Junk after the tag is rare, so only search further when needed
    for size in [8 * 1024, 256 * 1024] {
        let size = available.min(size);
        let data = source.bytes(start, size)?;
        if let Some((offset, header)) = find_frame(&data, size == available) {
            let audio_size = available - offset as u64;
            let (duration, bitrate) = read_vbr_header(&data[offset..], header, audio_size)
                .unwrap_or_else(|| {
                    let nanos = u128::from(audio_size) * 8_000_000_000 / u128::from(header.bitrate);
                    (Duration::from_nanos(nanos as u64), Some(header.bitrate))
                });
            return Ok(Properties {
                container: Container::Mp3,
                codec: Codec::Mp3,
                duration: Some(duration),
                bitrate,
                sample_rate: header.sample_rate,
                channels: header.channels,
            });
        }
    }
    Err(Error::Unsupported)
}

/// Read the duration and bitrate from the Xing, Info or VBRI header in the first frame.
fn read_vbr_header(
    data: &[u8],
    header: FrameHeader,
    audio_size: u64,
) -> Option<(Duration, Option<u32>)> {
    let u32_at = |offset: usize| {
        let bytes = data.get(offset..offset + 4)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };
    let side_info_size = match (header.is_mpeg1, header.channels) {
        (true, 1) => 17,
        (true, _) => 32,
        (false, 1) => 9,
        (false, _) => 17,
    };
    let xing = 4 + side_info_size;
    let vbri = 4 + 32;

    let mut encoder_padding = 0;
    let (frames, bytes) = if matches!(data.get(xing..xing + 4), Some(b"Xing" | b"Info")) {
        let flags = u32_at(xing + 4)?;
        let mut offset = xing + 8;
        let mut field = |flag: u32, size: usize| {
            let value = (flags & flag != 0).then_some(offset)?;
            offset += size;
            u32_at(value)
        };
        let frames = field(1, 4)?;
        let bytes = field(2, 4);
        field(4, 100);
        field(8, 4);
        // Encoders like LAME add the samples to cut off at the start and end
        if matches!(data.get(offset..offset + 3), Some(b"LAM" | b"Lav")) {
            let padding = u32_at(offset + 21)? >> 8;
            encoder_padding = u64::from((padding >> 12) + (padding & 0xfff));
        }
        (frames, bytes)
    } else if data.get(vbri..vbri + 4) == Some(b"VBRI") {
        (u32_at(vbri + 14)?, u32_at(vbri + 10))
    } else {
        return None;
    };
    if frames == 0 {
        return None;
    }

    let samples = u64::from(frames) * u64::from(header.samples());
    let full_duration = sample_duration(samples, header.sample_rate);
    let bytes = bytes
        .filter(|bytes| *bytes > 0)
        .map_or(audio_size, u64::from);
    let duration = sample_duration(
        samples.checked_sub(encoder_padding).unwrap_or(samples),
        header.sample_rate,
    )?;
    Some((duration, average_bitrate(bytes, full_duration)))
}
