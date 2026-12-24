/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use crate::fixtures::*;
use crate::{PNG, read};

fn files() -> Vec<Vec<u8>> {
    let mut id3v2_3 = mp3(
        3,
        0x80,
        &[
            text_frame(3, "TIT2", "Title"),
            text_frame(3, "COMM", "eng\0Comment"),
            frame(3, "APIC", &[b"\0image/png\0\x03\0", PNG].concat()),
        ],
    );
    id3v2_3.extend(ape(&[("Artist", 0, b"A\0B")]));
    id3v2_3.extend(id3v1(b"Title", b"Artist", 1, 1));
    let id3v2_4 = mp3(
        4,
        0,
        &[
            text_frame(4, "TXXX", "ARTISTS\0A\0B"),
            text_frame(4, "TCON", "(4)Eurodisco"),
            frame(4, "RVA2", b"album\0\x01\xfc\x00\x10\x40\x00"),
        ],
    );
    let m4a = m4a(&[
        text_item(b"\xa9nam", &["Title"]),
        atom(b"trkn", &data_atom(0, &[0, 0, 0, 3, 0, 12, 0, 0])),
        atom(b"covr", &data_atom(14, PNG)),
        freeform("com.apple.iTunes", "ISRC", &["GBUM71507082"]),
    ]);
    let comments = ["TITLE=Title", "METADATA_BLOCK_PICTURE=AAAA", "ALBUM=Album"];
    let cluster = |time| endless_element(0x1f43_b675, &webm_blocks(time));
    let webm = webm(
        "webm",
        &[
            seek_head(&[(0x1254_c367, 60)]),
            webm_tracks(&[(2, "A_OPUS")]),
            webm_tags(&[webm_tag(
                &[(0x68ca, 50)],
                &[simple_tag(
                    "TITLE",
                    "Album",
                    &[simple_tag("SORT_WITH", "A", &[])],
                )],
            )]),
            attachments(&[("cover.png", "image/png", PNG)]),
            cluster(0),
            cluster(1000),
        ],
    );
    let ogg = [vorbis(&comments), opus(&comments)];
    [vec![id3v2_3, id3v2_4, m4a, webm], ogg.to_vec()].concat()
}

fn read_all(data: &[u8]) {
    let _ = audio_metadata::read_from(Cursor::new(data));
    let _ = audio_metadata::read_pictures_from(Cursor::new(data));
}

#[test]
fn truncated_files_do_not_panic() {
    for data in files() {
        for len in 0..data.len() {
            read_all(&data[..len]);
        }
    }
}

#[test]
fn damaged_files_do_not_panic() {
    for mut data in files() {
        for index in 0..data.len().min(2000) {
            let original = data[index];
            for value in [0, 1, 0x7f, 0xff] {
                data[index] = value;
                read_all(&data);
            }
            data[index] = original;
        }
    }
}

/// Counts the bytes read from a file that is mostly a hole
struct HugeFile {
    start: Vec<u8>,
    end: Vec<u8>,
    len: u64,
    position: u64,
    read_count: u64,
}

impl Read for HugeFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let end_offset = self.len - self.end.len() as u64;
        for (offset, byte) in (self.position..self.len).zip(buffer.iter_mut()) {
            *byte = if offset >= end_offset {
                self.end[(offset - end_offset) as usize]
            } else {
                self.start.get(offset as usize).copied().unwrap_or(0)
            };
        }
        let count = (self.len - self.position).min(buffer.len() as u64);
        self.position += count;
        self.read_count += count;
        Ok(count as usize)
    }
}

impl Seek for HugeFile {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.position = match position {
            SeekFrom::Start(offset) => offset,
            SeekFrom::End(offset) => self.len.saturating_add_signed(offset),
            SeekFrom::Current(offset) => self.position.saturating_add_signed(offset),
        };
        Ok(self.position)
    }
}

#[test]
fn audio_and_pictures_are_not_read() {
    const LEN: u64 = 8 << 30;

    // MP4 with the movie after more than 4 GiB of media, and a picture of 40 MB in an ID3 tag
    let movie = moov(&aac_track(), &[text_item(b"\xa9nam", &["Title"])]);
    let mut start = ftyp();
    let media_size = LEN - start.len() as u64 - movie.len() as u64;
    start.extend(1u32.to_be_bytes());
    start.extend(b"mdat");
    start.extend(media_size.to_be_bytes());

    let mut picture = b"APIC".to_vec();
    picture.extend(40_000_000u32.to_be_bytes());
    picture.extend([0; 2]);
    let mut tag = b"ID3\x03\0\0".to_vec();
    tag.extend(syncsafe(40_000_010));
    tag.extend(picture);

    // WebM of which only the first and last cluster have contents, with the tags at the end
    let cluster = |size: u64| {
        let header = element(0x1f43_b675, &[]);
        [&header[..4], &(size | 1 << 56).to_be_bytes()].concat()
    };
    let last_cluster = element(0x1f43_b675, &webm_blocks(9960));
    let tags = webm_tags(&[webm_tag(&[], &[simple_tag("TITLE", "Title", &[])])]);
    let webm_end = [last_cluster, tags].concat();
    let mut webm_start = element(0x1a45_dfa3, &element(0x4282, b"webm"));
    webm_start.extend(endless_element(0x1853_8067, &webm_tracks(&[(2, "A_OPUS")])));
    let cluster_size = LEN - webm_start.len() as u64 - 12 - webm_end.len() as u64;
    webm_start.extend(cluster(cluster_size));

    for (start, end, len) in [
        (webm_start, webm_end, LEN),
        (start, movie, LEN),
        (tag, mp3_frames(1000), 40_000_020 + 417_000),
    ] {
        let mut file = HugeFile {
            start,
            end,
            len,
            position: 0,
            read_count: 0,
        };
        assert!(audio_metadata::read_from(&mut file).is_ok());
        assert!(file.read_count < 40_000, "read {} bytes", file.read_count);
    }
}

#[test]
fn huge_declared_sizes_are_not_allocated() {
    // Comment count and size of 4 GiB
    let mut comments = b"\x03vorbis\0\0\0\0".to_vec();
    comments.extend([0xff; 8]);
    let data = [
        packet_pages(SERIAL, 2, 0, &vorbis_head()),
        packet_pages(SERIAL, 0, 0, &comments),
    ]
    .concat();
    assert_eq!(read(&data).extra, []);

    let mut huge = vec![0xff, 0xff, 0xff, 0xff];
    huge.extend(b"\xa9nam");
    huge.extend(1u32.to_be_bytes());
    huge.extend(b"data");
    huge.extend(u64::MAX.to_be_bytes());
    huge.extend([0; 20]);
    read(&m4a(&[huge]));
}

#[test]
fn number_of_tags_is_limited() {
    let comments = vec!["ARTIST=A"; 10_000];
    assert_eq!(read(&vorbis(&comments)).artists, ["A"]);
    let comments = (0..10_000).map(|n| format!("X={n}")).collect::<Vec<_>>();
    let comments = comments.iter().map(String::as_str).collect::<Vec<_>>();
    assert_eq!(read(&vorbis(&comments)).extra.len(), 4096);
}
