/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use audio_metadata::{Codec, Error, PictureKind};

use crate::fixtures::*;
use crate::{PNG, extra, read, read_error, read_pictures};

#[test]
fn aac_properties() {
    let metadata = read(&m4a(&[]));
    assert_eq!(metadata.codec, Codec::Aac);
    // The edit list cuts 50 milliseconds from the media
    assert_eq!(metadata.duration, Some(Duration::from_millis(9950)));
    assert_eq!(metadata.bitrate, Some(8040));
    assert_eq!(metadata.sample_rate, 44100);
    assert_eq!(metadata.channels, 2);
}

#[test]
fn all_atom_orders_and_sizes() {
    let moov = moov(&aac_track(), &[text_item(b"\xa9nam", &["Title"])]);
    let mut large = 1u32.to_be_bytes().to_vec();
    large.extend(b"mdat");
    large.extend(10_016u64.to_be_bytes());
    large.extend([0; 10_000]);
    let mut endless = vec![0; 4];
    endless.extend(b"mdat");
    endless.extend([0; 10_000]);

    for data in [
        [ftyp(), atom(b"mdat", &[0; 10_000]), moov.clone()].concat(),
        [ftyp(), large.clone(), moov.clone()].concat(),
        [ftyp(), moov.clone(), large].concat(),
        [ftyp(), atom(b"free", &[0; 100]), moov, endless].concat(),
    ] {
        let metadata = read(&data);
        assert_eq!(metadata.title.as_deref(), Some("Title"));
        assert_eq!(metadata.bitrate, Some(8040));
    }
}

#[test]
fn he_aac_properties() {
    // Low complexity at 24000 Hz mono, extended to 48000 Hz with parametric stereo,
    // signaled explicitly and backwards compatible
    for config in [
        &[0xeb, 0x09, 0x88, 0x00][..],
        &[0x13, 0x08, 0x56, 0xe5, 0x9d, 0x48, 0x80],
    ] {
        let entry = sample_entry(b"mp4a", 24000, &esds(0x40, config));
        let metadata = read(&[ftyp(), moov(&track(b"soun", 0, &entry), &[])].concat());
        assert_eq!(metadata.sample_rate, 48000);
        assert_eq!(metadata.channels, 2);
        assert_eq!(metadata.duration, Some(Duration::from_secs(10)));
    }

    // Other codecs are not supported
    let audio = track(b"soun", 0, &sample_entry(b"alac", 0, &[]));
    let error = read_error(&[ftyp(), moov(&audio, &[])].concat());
    assert!(matches!(error, Error::Unsupported));
}

#[test]
fn standard_items() {
    let metadata = read(&m4a(&[
        text_item(b"\xa9nam", &["Title"]),
        text_item(b"\xa9ART", &["Tyler, The Creator"]),
        text_item(b"aART", &["Various"]),
        text_item(b"\xa9alb", &["Album"]),
        text_item(b"\xa9wrt", &["Composer"]),
        text_item(b"\xa9gen", &["Electronic"]),
        text_item(b"\xa9day", &["2015-09-25T07:00:00Z"]),
        atom(b"trkn", &data_atom(0, &[0, 0, 0, 3, 0, 12, 0, 0])),
        atom(b"disk", &data_atom(0, &[0, 0, 0, 1, 0, 0])),
        atom(b"cpil", &data_atom(21, &[1])),
        atom(b"tmpo", &data_atom(21, &[0, 120])),
        atom(b"rtng", &data_atom(21, &[1])),
        text_item(b"\xa9cmt", &["Comment"]),
        text_item(b"\xa9lyr", &["Line 1\rLine 2"]),
        text_item(b"cprt", &["Copyright"]),
        text_item(b"sonm", &["Title sort"]),
        text_item(b"soar", &["Artist sort"]),
        text_item(b"soal", &["Album sort"]),
        text_item(b"soaa", &["Album artist sort"]),
        text_item(b"soco", &["Composer sort"]),
        atom(b"pgap", &data_atom(21, &[0])),
        atom(b"cnID", &data_atom(21, &[0x3b, 0x9a, 0xca, 0x00])),
        atom(b"xtra", &data_atom(21, &[0xff, 0xfe])),
    ]));
    assert_eq!(metadata.title.as_deref(), Some("Title"));
    assert_eq!(metadata.artists, ["Tyler, The Creator"]);
    assert_eq!(metadata.album_artist.as_deref(), Some("Various"));
    assert_eq!(metadata.album.as_deref(), Some("Album"));
    assert_eq!(metadata.composers, ["Composer"]);
    assert_eq!(metadata.genres, ["Electronic"]);
    assert_eq!(metadata.date.as_deref(), Some("2015-09-25T07:00:00Z"));
    assert_eq!(metadata.year, Some(2015));
    assert_eq!((metadata.track, metadata.track_total), (Some(3), Some(12)));
    assert_eq!((metadata.disc, metadata.disc_total), (Some(1), None));
    assert!(metadata.compilation);
    assert_eq!(metadata.bpm, Some(120.0));
    assert_eq!(metadata.explicit, Some(true));
    assert_eq!(metadata.comment.as_deref(), Some("Comment"));
    assert_eq!(metadata.lyrics.as_deref(), Some("Line 1\rLine 2"));
    assert_eq!(metadata.copyright.as_deref(), Some("Copyright"));
    assert_eq!(metadata.title_sort.as_deref(), Some("Title sort"));
    assert_eq!(metadata.artist_sort.as_deref(), Some("Artist sort"));
    assert_eq!(metadata.album_sort.as_deref(), Some("Album sort"));
    assert_eq!(
        metadata.album_artist_sort.as_deref(),
        Some("Album artist sort")
    );
    assert_eq!(metadata.composer_sort.as_deref(), Some("Composer sort"));
    let expected = [("GAPLESS", "0"), ("cnID", "1000000000"), ("xtra", "-2")]
        .map(|(key, value)| (key.to_string(), value.to_string()));
    assert_eq!(metadata.extra, expected);
}

#[test]
fn repeated_values_and_genre_numbers() {
    let metadata = read(&m4a(&[
        text_item(b"\xa9ART", &["A", "B"]),
        text_item(b"\xa9ART", &["C"]),
        atom(b"gnre", &data_atom(0, &[0, 18])),
        atom(b"rtng", &data_atom(21, &[2])),
    ]));
    assert_eq!(metadata.artists, ["A", "B", "C"]);
    assert_eq!(metadata.artist.as_deref(), Some("A, B, C"));
    assert_eq!(metadata.genres, ["Rock"]);
    assert_eq!(metadata.explicit, Some(false));
}

#[test]
fn freeform_items() {
    let itunes = "com.apple.iTunes";
    let metadata = read(&m4a(&[
        text_item(b"\xa9ART", &["A & B"]),
        freeform(itunes, "ARTISTS", &["A", "B"]),
        freeform(itunes, "ISRC", &["GBUM71507082"]),
        freeform(itunes, "LABEL", &["Island"]),
        freeform(itunes, "MusicBrainz Track Id", &["recording"]),
        freeform(itunes, "MusicBrainz Album Artist Id", &["one", "two"]),
        freeform(itunes, "replaygain_album_gain", &["-7.5 dB"]),
        freeform(itunes, "iTunNORM", &[" 00001"]),
        freeform("org.example", "Thing", &["Value"]),
    ]));
    assert_eq!(metadata.artist.as_deref(), Some("A & B"));
    assert_eq!(metadata.artists, ["A", "B"]);
    assert_eq!(metadata.isrc.as_deref(), Some("GBUM71507082"));
    assert_eq!(metadata.label.as_deref(), Some("Island"));
    let ids = &metadata.musicbrainz;
    assert_eq!(ids.recording_id.as_deref(), Some("recording"));
    assert_eq!(ids.release_artist_ids, ["one", "two"]);
    assert_eq!(metadata.replay_gain.album_gain, Some(-7.5));
    assert_eq!(extra(&metadata, "iTunNORM"), ["00001"]);
    assert_eq!(extra(&metadata, "org.example:Thing"), ["Value"]);
}

#[test]
fn pictures() {
    let covers = [data_atom(14, PNG), data_atom(13, b"\xff\xd8\xffjpeg")].concat();
    let data = m4a(&[text_item(b"\xa9nam", &["Title"]), atom(b"covr", &covers)]);
    assert!(read(&data).has_picture);
    let pictures = read_pictures(&data);
    assert_eq!(pictures.len(), 2);
    assert_eq!(pictures[0].kind, PictureKind::FrontCover);
    assert_eq!(pictures[0].mime, "image/png");
    assert_eq!(pictures[0].data, PNG);
    assert_eq!(pictures[1].mime, "image/jpeg");
    assert!(!read(&m4a(&[])).has_picture);
}

#[test]
fn unsupported_and_incomplete_files() {
    let no_movie = [ftyp(), atom(b"mdat", &[0; 100])].concat();
    assert!(matches!(read_error(&no_movie), Error::Invalid(_)));
    for entry in [
        sample_entry(b"ac-3", 48000, &[]),
        // MP3 in MP4
        sample_entry(b"mp4a", 44100, &esds(0x6b, &[])),
    ] {
        let data = [ftyp(), moov(&track(b"soun", 0, &entry), &[])].concat();
        assert!(matches!(read_error(&data), Error::Unsupported));
    }
}
