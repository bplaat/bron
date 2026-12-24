/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use audio_metadata::{Codec, Container, Error, PictureKind};

use crate::fixtures::*;
use crate::{PNG, extra, read, read_error, read_pictures};

const CLUSTER: u32 = 0x1f43_b675;
const TARGET_LEVEL: u32 = 0x68ca;
const TARGET_TRACK: u32 = 0x63c5;
const TARGET_CHAPTER: u32 = 0x63c4;

fn opus_track() -> Vec<u8> {
    webm_tracks(&[(2, "A_OPUS")])
}

fn with_tags(tags: &[Vec<u8>]) -> Vec<u8> {
    let info = webm_info(10_000.0, "Info title");
    webm("webm", &[info, opus_track(), webm_tags(tags)])
}

#[test]
fn properties() {
    let cluster = element(CLUSTER, &[0; 9988]);
    let info = webm_info(10_000.0, "Title");
    let metadata = read(&webm(
        "webm",
        &[info.clone(), opus_track(), cluster.clone()],
    ));
    assert_eq!(metadata.container, Container::WebM);
    assert_eq!(metadata.container.mime(), "audio/webm");
    assert_eq!(metadata.codec, Codec::Opus);
    assert_eq!(metadata.duration, Some(Duration::from_secs(10)));
    assert_eq!(metadata.bitrate, Some(8000));
    assert_eq!(metadata.sample_rate, 48000);
    assert_eq!(metadata.channels, 2);
    assert_eq!(metadata.title.as_deref(), Some("Title"));

    // The bitrate leaves out what comes after the clusters
    let tracks = webm_tracks(&[(2, "A_AAC"), (2, "A_VORBIS")]);
    let tags = webm_tags(&[vec![0; 5000]]);
    let metadata = read(&webm("matroska", &[info, tracks, cluster, tags]));
    assert_eq!(metadata.codec, Codec::Vorbis);
    assert_eq!(metadata.sample_rate, 44100);
    assert_eq!(metadata.bitrate, Some(8000));
}

#[test]
fn live_recordings() {
    let clusters = [
        endless_element(CLUSTER, &webm_blocks(0)),
        endless_element(CLUSTER, &webm_blocks(5000)),
        endless_element(CLUSTER, &webm_blocks(9960)),
    ]
    .concat();
    let tags = webm_tags(&[webm_tag(&[], &[simple_tag("ARTIST", "Artist", &[])])]);
    let segment = [opus_track(), clusters, tags].concat();
    let mut data = webm("webm", &[]);
    data.truncate(data.len() - 12);
    data.extend(endless_element(0x1853_8067, &segment));
    let metadata = read(&data);
    assert_eq!(metadata.duration, Some(Duration::from_secs(10)));
    assert_eq!(metadata.artist.as_deref(), Some("Artist"));

    // Known sizes without a duration, where the tags are found by size or with a seek head
    let clusters = [
        element(CLUSTER, &webm_blocks(0)),
        element(CLUSTER, &webm_blocks(9960)),
    ]
    .concat();
    let tags = webm_tags(&[webm_tag(&[], &[simple_tag("ARTIST", "Artist", &[])])]);
    let position = seek_head(&[(0, 0)]).len() + opus_track().len() + clusters.len();
    for start in [vec![], seek_head(&[(0x1254_c367, position)])] {
        let metadata = read(&webm(
            "webm",
            &[start, opus_track(), clusters.clone(), tags.clone()],
        ));
        assert_eq!(metadata.duration, Some(Duration::from_secs(10)));
        assert_eq!(metadata.artist.as_deref(), Some("Artist"));
        assert_eq!(metadata.bitrate, Some(clusters.len() as u32 * 8 / 10));
    }
}

#[test]
fn seek_heads_that_point_to_each_other_end() {
    let head = seek_head(&[(0x114d_9b74, 0), (0x114d_9b74, 0), (0x1549_a966, 9999)]);
    let metadata = read(&webm("webm", &[head, opus_track()]));
    assert_eq!(metadata.duration, None);
}

#[test]
fn tags_without_a_level_are_about_the_file() {
    let metadata = read(&with_tags(&[webm_tag(
        &[],
        &[
            simple_tag("TITLE", "Title", &[]),
            simple_tag("ARTIST", "Tyler, The Creator", &[]),
            simple_tag("ALBUM", "Album", &[]),
            simple_tag("ALBUM_ARTIST", "Various", &[]),
            simple_tag("PART_NUMBER", "3", &[]),
            simple_tag("DATE", "20220925", &[]),
            simple_tag("DESCRIPTION", "Long", &[]),
            simple_tag("COMMENT", "Short", &[]),
            simple_tag("PURL", "https://example.com", &[]),
        ],
    )]));
    assert_eq!(metadata.title.as_deref(), Some("Title"));
    assert_eq!(metadata.artists, ["Tyler, The Creator"]);
    assert_eq!(metadata.album.as_deref(), Some("Album"));
    assert_eq!(metadata.album_artists, ["Various"]);
    assert_eq!(metadata.track, Some(3));
    assert_eq!(metadata.date.as_deref(), Some("20220925"));
    assert_eq!(metadata.year, Some(2022));
    assert_eq!(metadata.comment.as_deref(), Some("Short"));
    assert_eq!(extra(&metadata, "DESCRIPTION"), ["Long"]);
    assert_eq!(extra(&metadata, "PURL"), ["https://example.com"]);
    assert_eq!(metadata.extra.len(), 2);
}

#[test]
fn tag_levels() {
    let sort = |name| simple_tag("SORT_WITH", name, &[]);
    let album = webm_tag(
        &[(TARGET_LEVEL, 50)],
        &[
            simple_tag("TITLE", "Album", &[sort("Album sort")]),
            simple_tag("ARTIST", "Various", &[sort("Various sort")]),
            simple_tag("TOTAL_PARTS", "12", &[]),
            simple_tag("DATE_RELEASED", "2015-09-25", &[]),
            simple_tag("REPLAYGAIN_GAIN", "-7.5 dB", &[]),
        ],
    );
    let track = webm_tag(
        &[(TARGET_LEVEL, 30), (TARGET_TRACK, 7)],
        &[
            simple_tag("TITLE", "Title", &[]),
            simple_tag("PART_NUMBER", "3", &[]),
            simple_tag("REPLAYGAIN_GAIN", "-6 dB", &[]),
            simple_tag("ORIGINAL", "", &[simple_tag("TITLE", "First", &[])]),
        ],
    );
    let disc = webm_tag(
        &[(TARGET_LEVEL, 40)],
        &[simple_tag("PART_NUMBER", "2", &[])],
    );
    let collection = webm_tag(&[(TARGET_LEVEL, 70)], &[simple_tag("TITLE", "Series", &[])]);
    let others = [(TARGET_TRACK, 8), (TARGET_CHAPTER, 1)]
        .map(|target| webm_tag(&[target], &[simple_tag("TITLE", "Other", &[])]));
    let tags = [album.clone(), disc, track, collection, others.concat()];
    let metadata = read(&with_tags(&tags));
    assert_eq!(metadata.title.as_deref(), Some("Title"));
    assert_eq!(metadata.album.as_deref(), Some("Album"));
    assert_eq!(metadata.album_sort.as_deref(), Some("Album sort"));
    assert_eq!(metadata.album_artist.as_deref(), Some("Various"));
    assert_eq!(metadata.album_artist_sort.as_deref(), Some("Various sort"));
    // The track artist is that of the album unless there is another one
    assert_eq!(metadata.artist.as_deref(), Some("Various"));
    assert_eq!((metadata.track, metadata.track_total), (Some(3), Some(12)));
    assert_eq!(metadata.disc, Some(2));
    assert_eq!(metadata.date.as_deref(), Some("2015-09-25"));
    assert_eq!(metadata.replay_gain.album_gain, Some(-7.5));
    assert_eq!(metadata.replay_gain.track_gain, Some(-6.0));
    assert_eq!(extra(&metadata, "ORIGINAL/TITLE"), ["First"]);
    assert_eq!(extra(&metadata, "COLLECTION:TITLE"), ["Series"]);
    assert_eq!(metadata.extra.len(), 2);

    let artist = webm_tag(
        &[(TARGET_LEVEL, 30)],
        &[simple_tag("ARTIST", "Artist", &[])],
    );
    let metadata = read(&with_tags(&[album, artist]));
    assert_eq!(metadata.title.as_deref(), Some("Info title"));
    assert_eq!(metadata.artists, ["Artist"]);
}

#[test]
fn attached_pictures() {
    let files = attachments(&[
        ("font.ttf", "font/ttf", b"font"),
        ("cover.png", "image/png", PNG),
        ("booklet.png", "image/png", PNG),
    ]);
    let data = webm(
        "matroska",
        &[webm_info(10_000.0, "Title"), opus_track(), files],
    );
    assert!(read(&data).has_picture);
    let pictures = read_pictures(&data);
    let kinds = pictures.iter().map(|picture| picture.kind);
    assert_eq!(
        kinds.collect::<Vec<_>>(),
        [PictureKind::FrontCover, PictureKind::Other]
    );
    assert_eq!(pictures[0].mime, "image/png");
    assert_eq!(pictures[0].data, PNG);
}

#[test]
fn videos_and_other_formats_are_unsupported() {
    for data in [
        webm("webm", &[webm_tracks(&[(2, "A_OPUS"), (1, "V_VP9")])]),
        webm("matroska", &[webm_tracks(&[(2, "A_FLAC")])]),
        webm("other", &[opus_track()]),
    ] {
        assert!(matches!(read_error(&data), Error::Unsupported));
    }
    assert!(matches!(read_error(&webm("webm", &[])), Error::Invalid(_)));
}
