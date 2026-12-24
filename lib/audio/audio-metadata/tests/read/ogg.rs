/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use audio_metadata::{Codec, Error, PictureKind};
use base64::prelude::{BASE64_STANDARD, Engine};

use crate::fixtures::*;
use crate::{PNG, extra, read, read_error, read_pictures};

fn picture_comment(data: &[u8]) -> String {
    let mut block = 4u32.to_be_bytes().to_vec();
    for text in ["image/png", "Back"] {
        block.extend((text.len() as u32).to_be_bytes());
        block.extend(text.as_bytes());
    }
    block.extend([0; 16]);
    block.extend((data.len() as u32).to_be_bytes());
    block.extend(data);
    format!("METADATA_BLOCK_PICTURE={}", BASE64_STANDARD.encode(block))
}

#[test]
fn properties() {
    let metadata = read(&vorbis(&[]));
    assert_eq!(metadata.codec, Codec::Vorbis);
    assert_eq!(metadata.duration, Some(Duration::from_secs(10)));
    assert_eq!(metadata.sample_rate, 44100);
    assert_eq!(metadata.channels, 2);
    // A page of 1000 bytes with a header of 31 bytes
    assert_eq!(metadata.bitrate, Some(825));

    let metadata = read(&opus(&[]));
    assert_eq!(metadata.codec, Codec::Opus);
    assert_eq!(metadata.duration, Some(Duration::from_secs(10)));
    assert_eq!(metadata.sample_rate, 48000);
}

#[test]
fn comments() {
    let metadata = read(&vorbis(&[
        "title=Title",
        "ARTIST=Tyler, The Creator",
        "ARTIST=Other=Artist",
        "ALBUM ARTIST=Various",
        "TRACKNUMBER=03",
        "TOTALTRACKS=12",
        "DISCNUMBER=1/2",
        "DATE=2015-09-25",
        "ORIGINALDATE=1999",
        "GENRE=Rock",
        "GENRE=Pop",
        "GENRE=Rock",
        "ORGANIZATION=Island",
        "UNSYNCEDLYRICS=Lyrics",
        "MUSICBRAINZ_TRACKID=recording",
        "MUSICBRAINZ_RELEASETRACKID=track",
        "CUSTOM=One",
        "CUSTOM=Two",
        "NOT A COMMENT",
        "EMPTY=",
    ]));
    assert_eq!(metadata.title.as_deref(), Some("Title"));
    assert_eq!(metadata.artists, ["Tyler, The Creator", "Other=Artist"]);
    assert_eq!(metadata.album_artist.as_deref(), Some("Various"));
    assert_eq!((metadata.track, metadata.track_total), (Some(3), Some(12)));
    assert_eq!((metadata.disc, metadata.disc_total), (Some(1), Some(2)));
    assert_eq!(metadata.year, Some(2015));
    assert_eq!(metadata.original_date.as_deref(), Some("1999"));
    assert_eq!(metadata.genres, ["Rock", "Pop"]);
    assert_eq!(metadata.label.as_deref(), Some("Island"));
    assert_eq!(metadata.lyrics.as_deref(), Some("Lyrics"));
    let ids = &metadata.musicbrainz;
    assert_eq!(ids.recording_id.as_deref(), Some("recording"));
    assert_eq!(ids.track_id.as_deref(), Some("track"));
    assert_eq!(extra(&metadata, "CUSTOM"), ["One", "Two"]);
    assert_eq!(metadata.extra.len(), 2);
}

#[test]
fn comments_with_other_names() {
    let metadata = read(&vorbis(&["DESCRIPTION=Nice", "TSRC=GBUM71507082"]));
    assert_eq!(metadata.comment.as_deref(), Some("Nice"));
    assert_eq!(metadata.isrc.as_deref(), Some("GBUM71507082"));

    let metadata = read(&vorbis(&["DESCRIPTION=Long", "COMMENT=Nice"]));
    assert_eq!(metadata.comment.as_deref(), Some("Nice"));
    assert_eq!(extra(&metadata, "DESCRIPTION"), ["Long"]);
}

#[test]
fn opus_gain_uses_the_replay_gain_scale() {
    let metadata = read(&opus(&["R128_TRACK_GAIN=-1280", "R128_ALBUM_GAIN=256"]));
    assert_eq!(metadata.replay_gain.track_gain, Some(0.0));
    assert_eq!(metadata.replay_gain.album_gain, Some(6.0));
}

#[test]
fn large_pictures_span_pages() {
    let image = [PNG, &[7; 200_000]].concat();
    let picture = picture_comment(&image);
    for data in [
        vorbis(&["TITLE=Before", &picture, "ALBUM=After"]),
        opus(&["TITLE=Before", &picture, "ALBUM=After"]),
    ] {
        let metadata = read(&data);
        assert!(metadata.has_picture);
        assert_eq!(metadata.title.as_deref(), Some("Before"));
        assert_eq!(metadata.album.as_deref(), Some("After"));
        assert_eq!(metadata.extra, []);
        assert_eq!(metadata.bitrate, Some(825));

        let pictures = read_pictures(&data);
        assert_eq!(pictures.len(), 1);
        assert_eq!(pictures[0].kind, PictureKind::BackCover);
        assert_eq!(pictures[0].description, "Back");
        assert!(pictures[0].data == image);
    }
}

#[test]
fn other_streams_are_skipped() {
    let other = SERIAL + 1;
    let mut data = packet_pages(other, 2, 0, b"fishead\0 some other stream");
    data.extend(packet_pages(SERIAL, 2, 0, &vorbis_head()));
    data.extend(packet_pages(other, 0, 0, &[1; 100]));
    let comments = comment_packet(b"\x03vorbis", &["TITLE=Title"]);
    data.extend(packet_pages(SERIAL, 0, 0, &comments));
    data.extend(packet_pages(SERIAL, 0, 441_000, &[0; 1000]));
    // A page in which no packet ends has no position
    data.extend(packet_pages(SERIAL, 0, u64::MAX, &[0; 100]));
    data.extend(packet_pages(other, 4, 999_999, &[0; 150_000]));
    let metadata = read(&data);
    assert_eq!(metadata.title.as_deref(), Some("Title"));
    assert_eq!(metadata.duration, Some(Duration::from_secs(10)));

    let flac = packet_pages(SERIAL, 2, 0, b"\x7fFLAC\x01\0\0\x01fLaC and more");
    assert!(matches!(read_error(&flac), Error::Unsupported));
}

#[test]
fn damaged_comments_keep_the_audio() {
    let mut comments = comment_packet(b"\x03vorbis", &["TITLE=Title", "ALBUM=Album"]);
    comments.truncate(comments.len() - 3);
    let data = [
        packet_pages(SERIAL, 2, 0, &vorbis_head()),
        packet_pages(SERIAL, 0, 0, &comments),
        packet_pages(SERIAL, 4, 441_000, &[0; 1000]),
    ]
    .concat();
    let metadata = read(&data);
    assert_eq!(metadata.title.as_deref(), Some("Title"));
    assert_eq!(metadata.album, None);
    assert_eq!(metadata.duration, Some(Duration::from_secs(10)));
}
