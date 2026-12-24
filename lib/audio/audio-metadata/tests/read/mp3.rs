/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use audio_metadata::{Codec, Error, PictureKind};

use crate::fixtures::*;
use crate::{PNG, extra, read, read_error, read_pictures};

/// Text frame body with an encoding
fn encoded(encoding: u8, text: &[u8]) -> Vec<u8> {
    [&[encoding], text].concat()
}

#[test]
fn constant_bitrate_duration_is_estimated() {
    let metadata = read(&mp3_frames(100));
    assert_eq!(metadata.codec, Codec::Mp3);
    assert_eq!(metadata.bitrate, Some(128_000));
    assert_eq!(metadata.sample_rate, 44100);
    assert_eq!(metadata.channels, 2);
    assert_eq!(metadata.duration, Some(Duration::from_micros(2_606_250)));
    assert!(!metadata.has_picture);
}

#[test]
fn xing_header_gives_exact_duration() {
    let mut data = mp3_frames(4);
    data[36..40].copy_from_slice(b"Xing");
    data[43] = 0xf;
    data[44..48].copy_from_slice(&1000u32.to_be_bytes());
    data[48..52].copy_from_slice(&500_000u32.to_be_bytes());
    let metadata = read(&data);
    let duration = Duration::from_nanos(1_152_000 * 1_000_000_000 / 44100);
    assert_eq!(metadata.duration, Some(duration));
    assert_eq!(metadata.bitrate, Some(153_125));

    // LAME stores the encoder delay and padding, both of 576 samples
    data[156..160].copy_from_slice(b"LAME");
    data[177..180].copy_from_slice(&[0x24, 0x02, 0x40]);
    let duration = Duration::from_nanos(1_150_848 * 1_000_000_000 / 44100);
    assert_eq!(read(&data).duration, Some(duration));
}

#[test]
fn vbri_header_gives_exact_duration() {
    let mut data = mp3_frames(4);
    data[36..40].copy_from_slice(b"VBRI");
    data[46..50].copy_from_slice(&500_000u32.to_be_bytes());
    data[50..54].copy_from_slice(&1000u32.to_be_bytes());
    let metadata = read(&data);
    assert_eq!(metadata.duration.map(|d| d.as_millis()), Some(26_122));
    assert_eq!(metadata.bitrate, Some(153_125));
}

#[test]
fn low_sample_rate_mono_and_junk_before_audio() {
    let mut frame = vec![0; 208];
    frame[..4].copy_from_slice(&[0xff, 0xf3, 0x84, 0xc0]); // MPEG-2, 64 kbps, 24000 Hz
    frame.resize(192, 0);
    let mut data = id3v2(3, 0, &text_frame(3, "TIT2", "Junk"));
    data.extend([0; 10_000]);
    data.extend(frame.repeat(10));
    let metadata = read(&data);
    assert_eq!(metadata.sample_rate, 24000);
    assert_eq!(metadata.channels, 1);
    assert_eq!(metadata.duration, Some(Duration::from_millis(240)));
}

#[test]
fn all_versions_have_the_same_tags() {
    let names = [
        ["TT2", "TIT2", "TIT2"],
        ["TP1", "TPE1", "TPE1"],
        ["TP2", "TPE2", "TPE2"],
        ["TAL", "TALB", "TALB"],
        ["TRK", "TRCK", "TRCK"],
        ["TPA", "TPOS", "TPOS"],
        ["TYE", "TYER", "TDRC"],
        ["TCP", "TCMP", "TCMP"],
        ["TBP", "TBPM", "TBPM"],
        ["TCO", "TCON", "TCON"],
        ["TS2", "TSO2", "TSO2"],
    ];
    let values = [
        "Title",
        "Tyler, The Creator",
        "Various",
        "Album",
        "3/12",
        "1/2",
        "2015",
        "1",
        "127.5",
        "(17)",
        "Various Sort",
    ];
    for version in 2..=4 {
        let frames = names
            .iter()
            .zip(values)
            .map(|(names, value)| text_frame(version, names[usize::from(version) - 2], value))
            .collect::<Vec<_>>();
        let metadata = read(&mp3(version, 0, &frames));
        assert_eq!(metadata.title.as_deref(), Some("Title"));
        assert_eq!(metadata.artist.as_deref(), Some("Tyler, The Creator"));
        assert_eq!(metadata.artists, ["Tyler, The Creator"]);
        assert_eq!(metadata.album_artists, ["Various"]);
        assert_eq!(metadata.album.as_deref(), Some("Album"));
        assert_eq!((metadata.track, metadata.track_total), (Some(3), Some(12)));
        assert_eq!((metadata.disc, metadata.disc_total), (Some(1), Some(2)));
        assert_eq!(metadata.year, Some(2015));
        assert!(metadata.compilation);
        assert_eq!(metadata.bpm, Some(127.5));
        assert_eq!(metadata.genres, ["Rock"]);
        assert_eq!(metadata.album_artist_sort.as_deref(), Some("Various Sort"));
        assert_eq!(metadata.extra, []);
    }
}

#[test]
fn text_encodings() {
    let big_endian = "B\u{f6}rk \u{1f3b5}"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    for body in [
        encoded(1, &utf16_le("B\u{f6}rk \u{1f3b5}")),
        encoded(1, &[&[0xfe, 0xff], &big_endian[..]].concat()),
        encoded(2, &big_endian),
        encoded(3, "B\u{f6}rk \u{1f3b5}\0".as_bytes()),
    ] {
        let metadata = read(&mp3(4, 0, &[frame(4, "TPE1", &body)]));
        assert_eq!(metadata.artist.as_deref(), Some("B\u{f6}rk \u{1f3b5}"));
    }
    let latin1 = frame(3, "TPE1", &encoded(0, b"Bj\xf6rk"));
    assert_eq!(
        read(&mp3(3, 0, &[latin1])).artist.as_deref(),
        Some("Bj\u{f6}rk")
    );
}

#[test]
fn multiple_values() {
    let utf16 = [&utf16_le("A\0")[..], &utf16_le("B")].concat();
    for body in [encoded(3, b"A\0B"), encoded(1, &utf16)] {
        let metadata = read(&mp3(4, 0, &[frame(4, "TPE1", &body)]));
        assert_eq!(metadata.artist.as_deref(), Some("A, B"));
        assert_eq!(metadata.artists, ["A", "B"]);
    }

    let metadata = read(&mp3(3, 0, &[text_frame(3, "TPE1", "AC/DC")]));
    assert_eq!(metadata.artists, ["AC/DC"]);

    let frames = [
        text_frame(4, "TPE1", "A feat. B"),
        text_frame(4, "TXXX", "ARTISTS\0A\0B"),
    ];
    let metadata = read(&mp3(4, 0, &frames));
    assert_eq!(metadata.artist.as_deref(), Some("A feat. B"));
    assert_eq!(metadata.artists, ["A", "B"]);
}

#[test]
fn genres() {
    for (text, genres) in [
        ("17", &["Rock"][..]),
        ("(17)", &["Rock"]),
        ("(17)Rock", &["Rock"]),
        ("(4)Eurodisco", &["Disco", "Eurodisco"]),
        ("(51)(39)", &["Techno-Industrial", "Noise"]),
        ("(RX)(CR)", &["Remix", "Cover"]),
        ("((Foo)", &["(Foo)"]),
        ("(Foo) Bar", &["(Foo) Bar"]),
        (
            "191\0Rock; Pop\x0099999",
            &["Psybient", "Rock; Pop", "99999"],
        ),
    ] {
        let metadata = read(&mp3(4, 0, &[text_frame(4, "TCON", text)]));
        assert_eq!(metadata.genres, genres, "{text}");
    }
}

#[test]
fn comments_lyrics_and_other_frames() {
    let comment = [&[1][..], b"eng", &utf16_le("\0"), &utf16_le("Nice")].concat();
    let frames = [
        text_frame(3, "COMM", "engiTunNORM\0 0000"),
        frame(3, "COMM", &comment),
        text_frame(3, "USLT", "eng\0Line 1\nLine 2"),
        text_frame(3, "TYER", "2015"),
        text_frame(3, "TDAT", "2509"),
        text_frame(3, "TORY", "1999"),
        text_frame(3, "TENC", "Someone"),
        text_frame(3, "TXXX", "Custom key\0Custom value"),
        text_frame(3, "IPLS", "producer\0Rick\0mix\0Andy"),
        frame(3, "WOAR", b"https://example.com"),
        text_frame(3, "WXXX", "Shop\0https://example.com/shop"),
        frame(3, "PRIV", b"owner\0\x01\x02"),
    ];
    let metadata = read(&mp3(3, 0, &frames));
    assert_eq!(metadata.comment.as_deref(), Some("Nice"));
    assert_eq!(metadata.lyrics.as_deref(), Some("Line 1\nLine 2"));
    assert_eq!(metadata.date.as_deref(), Some("2015-09-25"));
    assert_eq!(metadata.year, Some(2015));
    assert_eq!(metadata.original_date.as_deref(), Some("1999"));
    let expected = [
        ("COMMENT:iTunNORM", "0000"),
        ("ENCODEDBY", "Someone"),
        ("Custom key", "Custom value"),
        ("PRODUCER", "Rick"),
        ("MIX", "Andy"),
        ("WOAR", "https://example.com"),
        ("URL:Shop", "https://example.com/shop"),
    ]
    .map(|(key, value)| (key.to_string(), value.to_string()));
    assert_eq!(metadata.extra, expected);
}

#[test]
fn identifiers_and_replay_gain() {
    let recording = "f27ec8db-af05-4f36-916e-3d57f91ecf5e";
    let frames = [
        frame(
            4,
            "UFID",
            &[b"http://musicbrainz.org\0", recording.as_bytes()].concat(),
        ),
        text_frame(4, "TXXX", "MusicBrainz Album Id\0album"),
        text_frame(4, "TXXX", "MusicBrainz Release Track Id\0track"),
        text_frame(4, "TXXX", "MusicBrainz Artist Id\0first/second"),
        text_frame(4, "TXXX", "replaygain_track_gain\0-6.20 dB"),
        text_frame(4, "TXXX", "replaygain_track_peak\x000.988"),
        text_frame(4, "TXXX", "ITUNESADVISORY\x001"),
        frame(4, "RVA2", b"album\0\x01\xfc\x00\x10\x40\x00"),
    ];
    let metadata = read(&mp3(4, 0, &frames));
    let ids = &metadata.musicbrainz;
    assert_eq!(ids.recording_id.as_deref(), Some(recording));
    assert_eq!(ids.release_id.as_deref(), Some("album"));
    assert_eq!(ids.track_id.as_deref(), Some("track"));
    assert_eq!(ids.artist_ids, ["first", "second"]);
    let gain = metadata.replay_gain;
    assert_eq!(gain.track_gain, Some(-6.2));
    assert_eq!(gain.track_peak, Some(0.988));
    assert_eq!(gain.album_gain, Some(-2.0));
    assert_eq!(gain.album_peak, Some(0.5));
    assert_eq!(metadata.explicit, Some(true));
    assert_eq!(metadata.extra, []);
}

#[test]
fn values_that_do_not_parse_stay_available() {
    let frames = [
        text_frame(4, "TRCK", "A1"),
        text_frame(4, "TBPM", "fast"),
        text_frame(4, "TIT2", "First\0Second"),
    ];
    let metadata = read(&mp3(4, 0, &frames));
    assert_eq!(metadata.track, None);
    assert_eq!(extra(&metadata, "TRACKNUMBER"), ["A1"]);
    assert_eq!(extra(&metadata, "BPM"), ["fast"]);
    assert_eq!(metadata.title.as_deref(), Some("First"));
    assert_eq!(extra(&metadata, "TITLE"), ["Second"]);
}

#[test]
fn pictures() {
    let apic = [b"\x01image/jpg\0\x04", &utf16_le("Back\0")[..], PNG].concat();
    let link = b"\0-->\0\x03\0https://example.com/cover.png";
    let data = mp3(3, 0, &[frame(3, "APIC", &apic), frame(3, "APIC", link)]);
    assert!(read(&data).has_picture);
    let pictures = read_pictures(&data);
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].kind, PictureKind::BackCover);
    assert_eq!(pictures[0].mime, "image/png");
    assert_eq!(pictures[0].description, "Back");
    assert_eq!(pictures[0].data, PNG);

    let pic = frame(2, "PIC", &[b"\0PNG\x03\0", PNG].concat());
    let pictures = read_pictures(&mp3(2, 0, &[pic]));
    assert_eq!(pictures[0].kind, PictureKind::FrontCover);
    assert_eq!(pictures[0].data, PNG);
}

#[test]
fn unsynchronisation() {
    let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0x00, 0x01];
    let stuffed = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0x00, 0x00, 0x01];
    let head = b"\0image/jpeg\0\x03\0";

    // ID3v2.3 encodes the whole tag, with the frame sizes from before
    let mut body = frame(3, "APIC", &[head, &jpeg[..]].concat());
    body.truncate(body.len() - jpeg.len());
    body.extend(stuffed);
    body.extend(text_frame(3, "TIT2", "After"));
    let data = [id3v2(3, 0x80, &body), mp3_frames(4)].concat();
    assert_eq!(read(&data).title.as_deref(), Some("After"));
    assert_eq!(read_pictures(&data)[0].data, jpeg);

    // ID3v2.4 encodes each frame, here also with a data length
    let body = [&[0, 0, 0, 21][..], head, &stuffed[..]].concat();
    let data = mp3(4, 0, &[flagged_frame(4, "APIC", 3, &body)]);
    assert_eq!(read_pictures(&data)[0].data, jpeg);
}

#[test]
fn compressed_grouped_and_encrypted_frames() {
    let compressed = deflate::zlib_compress(b"\0Zipped", deflate::Level::Fast);
    let v3 = [&[0, 0, 0, 7, 1], &compressed[..]].concat();
    let data = mp3(3, 0, &[flagged_frame(3, "TIT2", 0xa0, &v3)]);
    assert_eq!(read(&data).title.as_deref(), Some("Zipped"));

    let v4 = [&[1, 0, 0, 0, 7], &compressed[..]].concat();
    let frames = [
        flagged_frame(4, "TIT2", 0x49, &v4),
        flagged_frame(4, "TALB", 0x04, b"\x01secret"),
    ];
    let metadata = read(&mp3(4, 0, &frames));
    assert_eq!(metadata.title.as_deref(), Some("Zipped"));
    assert_eq!(metadata.album, None);
}

#[test]
fn extended_headers_padding_and_footers() {
    let title = text_frame(3, "TIT2", "Title");
    let v3 = [&[0, 0, 0, 6, 0, 0, 0, 0, 0, 0], &title[..], &[0; 100]].concat();
    let data = [id3v2(3, 0x40, &v3), mp3_frames(4)].concat();
    assert_eq!(read(&data).title.as_deref(), Some("Title"));

    // The flag is also set without an extended header
    let data = [id3v2(3, 0x40, &title), mp3_frames(4)].concat();
    assert_eq!(read(&data).title.as_deref(), Some("Title"));

    let v4 = [&[0, 0, 0, 6, 1, 0], &title[..]].concat();
    let data = [id3v2(4, 0x50, &v4), vec![0; 10], mp3_frames(4)].concat();
    let metadata = read(&data);
    assert_eq!(metadata.title.as_deref(), Some("Title"));
    assert_eq!(metadata.duration, read(&mp3_frames(4)).duration);
}

#[test]
fn plain_frame_sizes_of_old_itunes_versions() {
    let long = "x".repeat(300);
    let mut wrong = text_frame(3, "TIT2", &long);
    wrong.extend(text_frame(4, "TALB", "Album"));
    let metadata = read(&[id3v2(4, 0, &wrong), mp3_frames(4)].concat());
    assert_eq!(metadata.title, Some(long));
    assert_eq!(metadata.album.as_deref(), Some("Album"));
}

#[test]
fn repeated_tags_and_three_letter_names_in_new_versions() {
    let data = [
        id3v2(3, 0, &text_frame(3, "TIT2", "First")),
        id3v2(3, 0, &text_frame(3, "TT2\0", "Other")),
        id3v2(3, 0, &text_frame(3, "TAL\0", "Album")),
        mp3_frames(4),
    ]
    .concat();
    let metadata = read(&data);
    assert_eq!(metadata.title.as_deref(), Some("First"));
    assert_eq!(metadata.album.as_deref(), Some("Album"));
    assert_eq!(metadata.extra, []);
}

#[test]
fn id3v1_fills_missing_tags() {
    let mut data = mp3_frames(4);
    data.extend(id3v1(b"Bj\xf6rk   ", "Zo\u{eb}".as_bytes(), 7, 17));
    let metadata = read(&data);
    assert_eq!(metadata.title.as_deref(), Some("Bj\u{f6}rk"));
    assert_eq!(metadata.artist.as_deref(), Some("Zo\u{eb}"));
    assert_eq!(metadata.year, Some(1999));
    assert_eq!(metadata.track, Some(7));
    assert_eq!(metadata.genres, ["Rock"]);
    assert_eq!(metadata.duration, read(&mp3_frames(4)).duration);

    let mut data = mp3(3, 0, &[text_frame(3, "TIT2", "A title that is too long")]);
    data.extend(id3v1(b"A title that", b"Artist", 0, 255));
    let metadata = read(&data);
    assert_eq!(metadata.title.as_deref(), Some("A title that is too long"));
    assert_eq!(metadata.artist.as_deref(), Some("Artist"));
    assert_eq!(metadata.track, None);
    assert_eq!(metadata.extra, []);
}

#[test]
fn ape_tags() {
    let cover = [b"cover.png\0", PNG].concat();
    let mut data = mp3_frames(4);
    data.extend(ape(&[
        ("Title", 0, b"Title"),
        ("Artist", 0, b"A\0B"),
        ("Track", 0, b"3/12"),
        ("Year", 0, b"2015"),
        ("Album Artist", 0, b"Various"),
        ("REPLAYGAIN_TRACK_GAIN", 0, b"+1.5 dB"),
        ("Cover Art (Front)", 2, &cover),
        ("MP3GAIN_UNDO", 0, b"+001"),
    ]));
    data.extend(id3v1(b"Other", b"Other", 1, 17));
    let metadata = read(&data);
    assert_eq!(metadata.title.as_deref(), Some("Title"));
    assert_eq!(metadata.artists, ["A", "B"]);
    assert_eq!((metadata.track, metadata.track_total), (Some(3), Some(12)));
    assert_eq!(metadata.date.as_deref(), Some("2015"));
    assert_eq!(metadata.album_artists, ["Various"]);
    assert_eq!(metadata.replay_gain.track_gain, Some(1.5));
    assert_eq!(metadata.genres, ["Rock"]);
    assert_eq!(extra(&metadata, "MP3GAIN_UNDO"), ["+001"]);
    assert_eq!(metadata.duration, read(&mp3_frames(4)).duration);
    assert!(metadata.has_picture);
    let pictures = read_pictures(&data);
    assert_eq!(pictures[0].kind, PictureKind::FrontCover);
    assert_eq!(pictures[0].data, PNG);
}

#[test]
fn other_formats_are_unsupported() {
    for data in [
        &b""[..],
        b"ID3",
        b"fLaC\0\0\0\x22 and more bytes",
        b"RIFF\0\0\0\0WAVEfmt ",
        &id3v2(3, 0, &text_frame(3, "TIT2", "No audio")),
        // Layer II
        &[[0xff, 0xfd, 0x90, 0]; 200].concat(),
    ] {
        assert!(matches!(read_error(data), Error::Unsupported));
    }
}
