/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{Read, Seek};

use base64::prelude::{BASE64_STANDARD_NO_PAD, Engine};

use crate::picture::{Picture, PictureKind};
use crate::source::Source;
use crate::tags::{Collector, MAX_PICTURE_SIZE, MAX_TEXT_SIZE};
use crate::{Codec, Container, Error, Properties, average_bitrate, sample_duration};

const MAX_STREAMS: usize = 32;
/// Enough for the largest picture in pages of 4 KiB
const MAX_HEADER_PAGES: usize = 32 * 1024;

// MARK: Pages
struct Page {
    is_first: bool,
    serial: u32,
    /// Offset of the contents
    start: u64,
    end: u64,
    /// Bytes until the end of the first packet
    packet_size: u64,
    /// The first packet goes on in the next page
    continues: bool,
}

fn read_page<R: Read + Seek>(source: &mut Source<R>, offset: u64) -> Result<Page, Error> {
    let header = source.array::<27>(offset)?;
    if !header.starts_with(b"OggS\0") {
        return Err(Error::Invalid("no Ogg page"));
    }
    let segment_count = u64::from(header[26]);
    let segments = source.bytes(offset + 27, segment_count)?;
    let start = offset + 27 + segment_count;
    let size = |segments: &[u8]| segments.iter().map(|size| u64::from(*size)).sum::<u64>();
    let packet_end = segments.iter().position(|size| *size < 255);
    Ok(Page {
        is_first: header[5] & 2 != 0,
        serial: u32::from_le_bytes([header[14], header[15], header[16], header[17]]),
        start,
        end: start + size(&segments),
        packet_size: size(&segments[..packet_end.map_or(segments.len(), |end| end + 1)]),
        continues: packet_end.is_none(),
    })
}

/// Reads a packet that can be spread over many pages
struct Packet<'a, R> {
    source: &'a mut Source<R>,
    serial: u32,
    offset: u64,
    available: u64,
    continues: bool,
    next_page: u64,
    page_count: usize,
}

impl<'a, R: Read + Seek> Packet<'a, R> {
    /// The packet that starts in the first page of the stream at or after an offset
    const fn new(source: &'a mut Source<R>, serial: u32, offset: u64) -> Self {
        Self {
            source,
            serial,
            offset,
            available: 0,
            continues: true,
            next_page: offset,
            page_count: 0,
        }
    }

    /// Handle the next bytes in parts that are each inside one page.
    fn advance(
        &mut self,
        mut len: u64,
        mut handle: impl FnMut(&mut Source<R>, u64, u64) -> Result<(), Error>,
    ) -> Result<(), Error> {
        while len > 0 {
            if self.available == 0 {
                if !self.continues || self.page_count == MAX_HEADER_PAGES {
                    return Err(Error::Invalid("Ogg packet ends too early"));
                }
                self.page_count += 1;
                let page = read_page(self.source, self.next_page)?;
                self.next_page = page.end;
                if page.serial == self.serial {
                    self.offset = page.start;
                    self.available = page.packet_size;
                    self.continues = page.continues;
                }
                continue;
            }
            let part = len.min(self.available);
            handle(self.source, self.offset, part)?;
            self.offset += part;
            self.available -= part;
            len -= part;
        }
        Ok(())
    }

    fn skip(&mut self, len: u64) -> Result<(), Error> {
        self.advance(len, |_, _, _| Ok(()))
    }

    /// Append bytes, this only allocates what the file really has.
    fn read(&mut self, len: u64, bytes: &mut Vec<u8>) -> Result<(), Error> {
        self.advance(len, |source, offset, part| {
            bytes.extend(source.bytes(offset, part)?);
            Ok(())
        })
    }

    fn u32_le(&mut self) -> Result<u32, Error> {
        let mut bytes = Vec::new();
        self.read(4, &mut bytes)?;
        Ok(bytes
            .iter()
            .rev()
            .fold(0, |value, byte| value << 8 | u32::from(*byte)))
    }
}

// MARK: Streams
pub(crate) fn read<R: Read + Seek>(
    source: &mut Source<R>,
    collector: &mut Collector,
) -> Result<Properties, Error> {
    // Other streams can start before the audio stream
    let mut offset = 0;
    for _ in 0..MAX_STREAMS {
        if offset == source.len() {
            break;
        }
        let page = read_page(source, offset)?;
        if !page.is_first {
            break;
        }
        offset = page.end;
        if page.packet_size < 19 {
            continue;
        }
        let head = source.array::<19>(page.start)?;
        let (codec, channels, rate, pre_skip, comment_magic) = if head.starts_with(b"\x01vorbis") {
            let rate = u32::from_le_bytes([head[12], head[13], head[14], head[15]]);
            (Codec::Vorbis, head[11], rate, 0, &b"\x03vorbis"[..])
        } else if head.starts_with(b"OpusHead") {
            let pre_skip = u16::from_le_bytes([head[10], head[11]]);
            (Codec::Opus, head[9], 48000, pre_skip, &b"OpusTags"[..])
        } else {
            continue;
        };
        if rate == 0 || channels == 0 {
            return Err(Error::Invalid("invalid Ogg stream header"));
        }

        let mut packet = Packet::new(source, page.serial, page.end);
        match read_comments(&mut packet, comment_magic, collector) {
            // Keep the comments before the damage
            Ok(()) | Err(Error::Invalid(_)) => {}
            Err(error) => return Err(error),
        }
        let audio_start = packet.next_page;
        let duration = read_last_granule(source, page.serial, audio_start)?
            .and_then(|granule| sample_duration(granule.saturating_sub(pre_skip.into()), rate));
        return Ok(Properties {
            container: Container::Ogg,
            codec,
            duration,
            bitrate: average_bitrate(source.len().saturating_sub(audio_start), duration),
            sample_rate: rate,
            channels,
        });
    }
    Err(Error::Unsupported)
}

/// Find the position in samples of the last page of a stream.
fn read_last_granule<R: Read + Seek>(
    source: &mut Source<R>,
    serial: u32,
    start: u64,
) -> Result<Option<u64>, Error> {
    source.find_last(start, source.len(), 18, |_, _, header| {
        if !header.starts_with(b"OggS\0") || header[14..] != serial.to_le_bytes() {
            return Ok(None);
        }
        let granule = header[6..14].try_into().ok().map(u64::from_le_bytes);
        // No packet ends in a page without a position
        Ok(granule.filter(|granule| *granule != u64::MAX))
    })
}

// MARK: Comments
fn read_comments<R: Read + Seek>(
    packet: &mut Packet<'_, R>,
    magic: &[u8],
    collector: &mut Collector,
) -> Result<(), Error> {
    const KEY_SIZE: u64 = 32;
    const MAX_ENCODED_PICTURE_SIZE: u64 = MAX_PICTURE_SIZE / 3 * 4;

    let mut start = Vec::new();
    packet.read(magic.len() as u64, &mut start)?;
    if start != magic {
        return Err(Error::Invalid("no Ogg comment header"));
    }
    let vendor_size = packet.u32_le()?;
    packet.skip(vendor_size.into())?;
    let count = packet.u32_le()?;
    for _ in 0..count {
        let size = u64::from(packet.u32_le()?);
        // Read the key first, so that pictures can be skipped
        let mut comment = Vec::new();
        packet.read(size.min(KEY_SIZE), &mut comment)?;
        let rest = size - comment.len() as u64;
        let key_size = comment.iter().position(|byte| *byte == b'=');
        let key = comment[..key_size.unwrap_or(0)].to_ascii_uppercase();
        let is_picture = matches!(key.as_slice(), b"METADATA_BLOCK_PICTURE" | b"COVERART");
        let max_size = if is_picture {
            MAX_ENCODED_PICTURE_SIZE
        } else {
            MAX_TEXT_SIZE
        };
        collector.has_picture |= is_picture;
        if is_picture != collector.wants_pictures || size > max_size {
            packet.skip(rest)?;
            continue;
        }
        packet.read(rest, &mut comment)?;

        if is_picture {
            let picture = decode_base64(&comment[key.len() + 1..]).and_then(|data| {
                if key == b"COVERART" {
                    let kind = PictureKind::FrontCover;
                    Some(Picture::new(kind, "", String::new(), &data))
                } else {
                    Picture::from_flac(&data)
                }
            });
            collector.pictures.extend(picture);
        } else if let Some((key, value)) = String::from_utf8_lossy(&comment).split_once('=') {
            collector.text(key, value);
        }
    }
    Ok(())
}

fn decode_base64(text: &[u8]) -> Option<Vec<u8>> {
    // Some programs add line breaks or forget the padding
    let text = text
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace() && *byte != b'=')
        .collect::<Vec<_>>();
    BASE64_STANDARD_NO_PAD.decode(text).ok()
}
