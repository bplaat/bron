/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// MARK: MP3
pub(crate) const MP3_FRAME_SIZE: usize = 417;

/// Silent MPEG-1 layer III frames of 128 kbps, 44100 Hz stereo
pub(crate) fn mp3_frames(count: usize) -> Vec<u8> {
    let mut frame = vec![0; MP3_FRAME_SIZE];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0]);
    frame.repeat(count)
}

/// MP3 file with an ID3v2 tag
pub(crate) fn mp3(version: u8, flags: u8, frames: &[Vec<u8>]) -> Vec<u8> {
    let mut data = id3v2(version, flags, &frames.concat());
    data.extend(mp3_frames(4));
    data
}

pub(crate) fn syncsafe(size: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| (size >> shift & 0x7f) as u8)
}

pub(crate) fn id3v2(version: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let mut data = vec![b'I', b'D', b'3', version, 0, flags];
    data.extend(syncsafe(body.len()));
    data.extend(body);
    data
}

pub(crate) fn frame(version: u8, id: &str, body: &[u8]) -> Vec<u8> {
    flagged_frame(version, id, 0, body)
}

pub(crate) fn flagged_frame(version: u8, id: &str, flags: u16, body: &[u8]) -> Vec<u8> {
    let mut data = id.as_bytes().to_vec();
    let size = (body.len() as u32).to_be_bytes();
    match version {
        2 => data.extend(&size[1..]),
        3 => data.extend(size),
        _ => data.extend(syncsafe(body.len())),
    }
    if version > 2 {
        data.extend(flags.to_be_bytes());
    }
    data.extend(body);
    data
}

/// Text frame in Latin-1
pub(crate) fn text_frame(version: u8, id: &str, text: &str) -> Vec<u8> {
    frame(version, id, &[&[0], text.as_bytes()].concat())
}

pub(crate) fn utf16_le(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().flat_map(u16::to_le_bytes);
    [0xff, 0xfe].into_iter().chain(units).collect()
}

pub(crate) fn id3v1(title: &[u8], artist: &[u8], track: u8, genre: u8) -> Vec<u8> {
    let mut tag = vec![0; 128];
    tag[..3].copy_from_slice(b"TAG");
    tag[3..3 + title.len()].copy_from_slice(title);
    tag[33..33 + artist.len()].copy_from_slice(artist);
    tag[93..97].copy_from_slice(b"1999");
    tag[126] = track;
    tag[127] = genre;
    tag
}

/// APEv2 tag from keys, item flags and values
pub(crate) fn ape(items: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (key, flags, value) in items {
        body.extend((value.len() as u32).to_le_bytes());
        body.extend(flags.to_le_bytes());
        body.extend(key.as_bytes());
        body.push(0);
        body.extend(*value);
    }
    let marker = |flags: u32| {
        let mut data = b"APETAGEX".to_vec();
        for value in [2000, body.len() as u32 + 32, items.len() as u32, flags] {
            data.extend(value.to_le_bytes());
        }
        data.extend([0; 8]);
        data
    };
    [marker(0xa000_0000), body.clone(), marker(0x8000_0000)].concat()
}

// MARK: MP4
pub(crate) fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut data = (body.len() as u32 + 8).to_be_bytes().to_vec();
    data.extend(kind);
    data.extend(body);
    data
}

pub(crate) fn data_atom(data_type: u32, value: &[u8]) -> Vec<u8> {
    let mut body = data_type.to_be_bytes().to_vec();
    body.extend([0; 4]);
    body.extend(value);
    atom(b"data", &body)
}

/// Item with UTF-8 values
pub(crate) fn text_item(kind: &[u8; 4], values: &[&str]) -> Vec<u8> {
    let values = values
        .iter()
        .map(|value| data_atom(1, value.as_bytes()))
        .collect::<Vec<_>>();
    atom(kind, &values.concat())
}

pub(crate) fn freeform(mean: &str, name: &str, values: &[&str]) -> Vec<u8> {
    let full_atom = |kind, text: &str| atom(kind, &[&[0; 4], text.as_bytes()].concat());
    let mut body = [full_atom(b"mean", mean), full_atom(b"name", name)].concat();
    for value in values {
        body.extend(data_atom(1, value.as_bytes()));
    }
    atom(b"----", &body)
}

/// Version 0 header atom with a timescale and duration
fn header(kind: &[u8; 4], timescale: u32, reserved: usize, duration: u32) -> Vec<u8> {
    let mut body = vec![0; 12];
    body.extend(timescale.to_be_bytes());
    body.resize(body.len() + reserved, 0);
    body.extend(duration.to_be_bytes());
    atom(kind, &body)
}

pub(crate) fn sample_entry(kind: &[u8; 4], rate: u16, config: &[u8]) -> Vec<u8> {
    let mut body = vec![0; 28];
    body[17] = 2;
    body[24..26].copy_from_slice(&rate.to_be_bytes());
    body.extend(config);
    atom(kind, &body)
}

/// Stream descriptor with a bitrate of 128 kbps
pub(crate) fn esds(object_type: u8, audio_config: &[u8]) -> Vec<u8> {
    let mut decoder = vec![object_type, 0x15, 0, 0, 0, 0, 0, 0, 0];
    decoder.extend(128_000u32.to_be_bytes());
    decoder.extend([5, audio_config.len() as u8]);
    decoder.extend(audio_config);
    let mut stream = vec![0, 1, 0, 4, 0x80, 0x80, 0x80, decoder.len() as u8];
    stream.extend(decoder);
    let mut body = vec![0, 0, 0, 0, 3, stream.len() as u8];
    body.extend(stream);
    atom(b"esds", &body)
}

/// Track of 441000 samples, of which the movie plays the given milliseconds
pub(crate) fn track(handler: &[u8; 4], played: u32, sample_entry: &[u8]) -> Vec<u8> {
    let handler = atom(b"hdlr", &[&[0; 8], &handler[..], &[0; 13]].concat());
    let descriptions = atom(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1], sample_entry].concat());
    let media = [
        header(b"mdhd", 44100, 0, 441_000),
        handler,
        atom(b"minf", &atom(b"stbl", &descriptions)),
    ];
    let body = [
        header(b"tkhd", 1, 4, played),
        atom(b"mdia", &media.concat()),
    ];
    atom(b"trak", &body.concat())
}

pub(crate) fn aac_track() -> Vec<u8> {
    let entry = sample_entry(b"mp4a", 44100, &esds(0x40, &[0x12, 0x10]));
    track(b"soun", 9950, &entry)
}

pub(crate) fn moov(tracks: &[u8], items: &[Vec<u8>]) -> Vec<u8> {
    let meta = [
        vec![0; 4],
        atom(b"hdlr", &[0; 25]),
        atom(b"ilst", &items.concat()),
    ];
    let user_data = atom(b"udta", &atom(b"meta", &meta.concat()));
    let movie = header(b"mvhd", 1000, 0, 9950);
    atom(b"moov", &[&movie, tracks, &user_data].concat())
}

pub(crate) fn ftyp() -> Vec<u8> {
    atom(b"ftyp", b"M4A \0\0\0\0")
}

pub(crate) fn m4a(items: &[Vec<u8>]) -> Vec<u8> {
    [
        ftyp(),
        moov(&aac_track(), items),
        atom(b"mdat", &[0; 10_000]),
    ]
    .concat()
}

// MARK: Ogg
pub(crate) const SERIAL: u32 = 0x1234_5678;

/// One page with already laced contents
fn page(serial: u32, flags: u8, granule: u64, segments: &[u8], body: &[u8]) -> Vec<u8> {
    let mut data = b"OggS\0".to_vec();
    data.push(flags);
    data.extend(granule.to_le_bytes());
    data.extend(serial.to_le_bytes());
    data.extend([0; 8]); // Sequence number and checksum, which are not checked
    data.push(segments.len() as u8);
    data.extend(segments);
    data.extend(body);
    data
}

/// Pages with a single packet
pub(crate) fn packet_pages(serial: u32, flags: u8, granule: u64, packet: &[u8]) -> Vec<u8> {
    let mut segments = vec![255; packet.len() / 255];
    segments.push((packet.len() % 255) as u8);
    let mut data = Vec::new();
    let mut body = packet;
    for (index, segments) in segments.chunks(255).enumerate() {
        let size = segments.iter().map(|size| usize::from(*size)).sum();
        let (part, rest) = body.split_at(size);
        let continued = u8::from(index > 0);
        data.extend(page(serial, flags | continued, granule, segments, part));
        body = rest;
    }
    data
}

pub(crate) fn comment_packet(magic: &[u8], comments: &[&str]) -> Vec<u8> {
    let mut data = magic.to_vec();
    data.extend(6u32.to_le_bytes());
    data.extend(b"vendor");
    data.extend((comments.len() as u32).to_le_bytes());
    for comment in comments {
        data.extend((comment.len() as u32).to_le_bytes());
        data.extend(comment.as_bytes());
    }
    data
}

pub(crate) fn vorbis_head() -> Vec<u8> {
    let mut data = b"\x01vorbis\0\0\0\0\x02".to_vec();
    data.extend(44100u32.to_le_bytes());
    data.extend([0; 14]);
    data
}

/// Ogg Vorbis file of ten seconds
pub(crate) fn vorbis(comments: &[&str]) -> Vec<u8> {
    [
        packet_pages(SERIAL, 2, 0, &vorbis_head()),
        packet_pages(SERIAL, 0, 0, &comment_packet(b"\x03vorbis", comments)),
        packet_pages(SERIAL, 4, 441_000, &[0; 1000]),
    ]
    .concat()
}

/// Ogg Opus file of ten seconds with a pre-skip of 312 samples
pub(crate) fn opus(comments: &[&str]) -> Vec<u8> {
    let mut head = b"OpusHead\x01\x02".to_vec();
    head.extend(312u16.to_le_bytes());
    head.extend(44100u32.to_le_bytes());
    head.extend([0; 3]);
    [
        packet_pages(SERIAL, 2, 0, &head),
        packet_pages(SERIAL, 0, 0, &comment_packet(b"OpusTags", comments)),
        packet_pages(SERIAL, 4, 480_312, &[0; 1000]),
    ]
    .concat()
}

// MARK: WebM
/// Element with an id that includes its length marker
pub(crate) fn element(id: u32, body: &[u8]) -> Vec<u8> {
    let mut data = element_id(id);
    data.extend((body.len() as u64 | 1 << 56).to_be_bytes());
    data.extend(body);
    data
}

/// Element without a known size
pub(crate) fn endless_element(id: u32, body: &[u8]) -> Vec<u8> {
    [&element_id(id)[..], &[0xff], body].concat()
}

fn element_id(id: u32) -> Vec<u8> {
    let zeros = id.leading_zeros() as usize / 8;
    id.to_be_bytes()[zeros..].to_vec()
}

pub(crate) fn webm(doc_type: &str, segment: &[Vec<u8>]) -> Vec<u8> {
    let header = element(0x1a45_dfa3, &element(0x4282, doc_type.as_bytes()));
    [header, element(0x1853_8067, &segment.concat())].concat()
}

/// Info with a duration in milliseconds
pub(crate) fn webm_info(duration: f32, title: &str) -> Vec<u8> {
    let body = [
        element(0x4489, &duration.to_be_bytes()),
        element(0x7ba9, title.as_bytes()),
    ];
    element(0x1549_a966, &body.concat())
}

/// Tracks with a type and codec
pub(crate) fn webm_tracks(tracks: &[(u8, &str)]) -> Vec<u8> {
    let audio = [element(0xb5, &44100f32.to_be_bytes()), element(0x9f, &[2])].concat();
    let entries = tracks.iter().map(|(kind, codec)| {
        let body = [
            element(0x73c5, &[7]),
            element(0x83, &[*kind]),
            element(0x86, codec.as_bytes()),
            element(0xe1, &audio),
        ];
        element(0xae, &body.concat())
    });
    element(0x1654_ae6b, &entries.collect::<Vec<_>>().concat())
}

/// Contents of a cluster with a block of 1000 bytes and a block group, 20 and 40 milliseconds later
pub(crate) fn webm_blocks(timestamp: u32) -> Vec<u8> {
    let block = |time: u8| [&[0x81, 0, time, 0][..], &[0; 1000]].concat();
    [
        element(0xe7, &timestamp.to_be_bytes()),
        element(0xa3, &block(20)),
        element(0xa0, &element(0xa1, &block(40))),
    ]
    .concat()
}

pub(crate) fn simple_tag(name: &str, value: &str, children: &[Vec<u8>]) -> Vec<u8> {
    let body = [
        element(0x45a3, name.as_bytes()),
        element(0x4487, value.as_bytes()),
        children.concat(),
    ];
    element(0x67c8, &body.concat())
}

/// Tag with the ids and numbers of its targets
pub(crate) fn webm_tag(targets: &[(u32, u8)], simple_tags: &[Vec<u8>]) -> Vec<u8> {
    let targets = targets
        .iter()
        .flat_map(|(id, value)| element(*id, &[*value]))
        .collect::<Vec<_>>();
    element(
        0x7373,
        &[element(0x63c0, &targets), simple_tags.concat()].concat(),
    )
}

pub(crate) fn webm_tags(tags: &[Vec<u8>]) -> Vec<u8> {
    element(0x1254_c367, &tags.concat())
}

pub(crate) fn attachments(files: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let files = files.iter().map(|(name, mime, data)| {
        let body = [
            element(0x466e, name.as_bytes()),
            element(0x4660, mime.as_bytes()),
            element(0x465c, data),
        ];
        element(0x61a7, &body.concat())
    });
    element(0x1941_a469, &files.collect::<Vec<_>>().concat())
}

/// Seek head with ids and positions in the segment, each entry has 34 bytes
pub(crate) fn seek_head(entries: &[(u32, usize)]) -> Vec<u8> {
    let entries = entries.iter().map(|(id, position)| {
        let body = [
            element(0x53ab, &id.to_be_bytes()),
            element(0x53ac, &(*position as u32).to_be_bytes()),
        ];
        element(0x4dbb, &body.concat())
    });
    element(0x114d_9b74, &entries.collect::<Vec<_>>().concat())
}
