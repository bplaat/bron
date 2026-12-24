/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A small library of generated files, for the tests of the server and desktop app.

use std::fs;
use std::path::Path;

use anyhow::Result;

use crate::context::Context;
use crate::library::Changes;
use crate::metadata::{SourceAlbum, SourceTrack, import_album};
use crate::models::AlbumKind;
use crate::scanner::{refresh_albums, refresh_artists};

// Tones of 30 seconds without tags, and of 10 seconds with the tags of the album "Formats"
const TONE_MP3: &[u8] = include_bytes!("fixtures/tone.mp3");
const TONE_M4A: &[u8] = include_bytes!("fixtures/tone.m4a");
const TONE_OGG: &[u8] = include_bytes!("fixtures/tone.ogg");
const TONE_OPUS: &[u8] = include_bytes!("fixtures/tone.opus");

// MARK: Library
struct TestAlbum {
    folder: &'static str,
    // Frames that all the tracks have
    tags: &'static [(&'static str, &'static str)],
    cover: TestCover,
    // Position in set, track number, title and artist
    tracks: &'static [(&'static str, &'static str, &'static str, &'static str)],
}

enum TestCover {
    None,
    Folder([u8; 3]),
    Picture([u8; 3]),
}

const ALBUMS: [TestAlbum; 5] = [
    TestAlbum {
        folder: "The Night Owls/Midnight Radio",
        tags: &[
            ("TALB", "Midnight Radio"),
            ("TPE2", "The Night Owls"),
            ("TDRC", "2019-10-04"),
            ("TCON", "Indie Rock"),
            ("TPUB", "Owl Records"),
            ("TCOP", "2019 Owl Records"),
        ],
        cover: TestCover::Folder([40, 60, 140]),
        tracks: &[
            ("1/2", "1/3", "Signal Lost", "The Night Owls"),
            (
                "1/2",
                "2/3",
                "Neon Rain",
                "The Night Owls\0Zo\u{eb} Lindstr\u{f6}m",
            ),
            ("1/2", "3/3", "Last Train Home", "The Night Owls"),
            ("2/2", "1/2", "Dawn Chorus", "The Night Owls"),
            ("2/2", "2/2", "Signal Found", "The Night Owls"),
        ],
    },
    TestAlbum {
        folder: "The Night Owls/First Light",
        tags: &[
            ("TALB", "First Light - EP"),
            ("TPE2", "The Night Owls"),
            ("TDRC", "2016"),
            ("TCON", "Indie Rock"),
        ],
        cover: TestCover::Picture([230, 150, 60]),
        tracks: &[
            ("1/1", "1/4", "Sunrise", "The Night Owls"),
            ("1/1", "2/4", "Open Window", "The Night Owls"),
            ("1/1", "3/4", "Coffee Steam", "The Night Owls"),
            ("1/1", "4/4", "Wide Awake", "The Night Owls"),
        ],
    },
    TestAlbum {
        folder: "Zo\u{eb} Lindstr\u{f6}m/Vinterljus",
        tags: &[
            ("TALB", "Vinterljus"),
            ("TPE2", "Zo\u{eb} Lindstr\u{f6}m"),
            ("TDRC", "2022-01-14"),
            ("TCON", "Folk"),
        ],
        cover: TestCover::Folder([150, 200, 210]),
        tracks: &[
            ("1/1", "1", "Sn\u{f6}flingor", "Zo\u{eb} Lindstr\u{f6}m"),
            ("1/1", "2", "Under isen", "Zo\u{eb} Lindstr\u{f6}m"),
            ("1/1", "3", "Vinterljus", "Zo\u{eb} Lindstr\u{f6}m"),
        ],
    },
    TestAlbum {
        folder: "Compilations/Summer Hits 2024",
        tags: &[
            ("TALB", "Summer Hits 2024"),
            ("TCMP", "1"),
            ("TDRC", "2024-06-01"),
            ("TCON", "Pop\0Dance"),
        ],
        cover: TestCover::Folder([240, 90, 120]),
        tracks: &[
            ("1/1", "1", "Beach Day", "Coral Kids"),
            ("1/1", "2", "Ice Cream Van", "DJ Parasol"),
            ("1/1", "3", "Heatwave", "The Night Owls"),
            ("1/1", "4", "Sandcastles", "Zo\u{eb} Lindstr\u{f6}m"),
        ],
    },
    TestAlbum {
        folder: "DJ Parasol/Umbrella",
        tags: &[
            ("TALB", "Umbrella - Single"),
            ("TPE2", "DJ Parasol"),
            ("TDRC", "2023-08-18"),
            ("TCON", "Dance"),
            ("TXXX", "ITUNESADVISORY\x001"),
        ],
        cover: TestCover::None,
        tracks: &[("1/1", "1/1", "Umbrella", "DJ Parasol")],
    },
];

/// Write some albums with all their metadata to a music folder
pub fn write_library(music_path: &Path) -> Result<()> {
    for album in ALBUMS {
        let folder = music_path.join(album.folder);
        fs::create_dir_all(&folder)?;
        let mut picture = None;
        match album.cover {
            TestCover::None => {}
            TestCover::Folder(color) => fs::write(folder.join("cover.jpg"), cover(color)?)?,
            TestCover::Picture(color) => picture = Some(cover(color)?),
        }
        for (disc, track, title, artist) in album.tracks {
            let mut tags = album.tags.to_vec();
            tags.extend([
                ("TPOS", *disc),
                ("TRCK", *track),
                ("TIT2", *title),
                ("TPE1", *artist),
            ]);
            let number = |position: &'static str| position.split('/').next().unwrap_or(position);
            let name = format!("{}-{} {title}.mp3", number(disc), number(track));
            fs::write(folder.join(name), mp3(&tags, picture.as_deref()))?;
        }
    }
    let folder = music_path.join("Static Garden/Formats");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("cover.jpg"), cover([90, 160, 90])?)?;
    fs::write(folder.join("01 Advanced Audio.m4a"), TONE_M4A)?;
    fs::write(folder.join("02 Vorbis Waltz.ogg"), TONE_OGG)?;
    fs::write(folder.join("03 Opus One.opus"), TONE_OPUS)?;
    Ok(())
}

/// Add catalog tracks to the library of [`write_library`]: a single of The Night Owls and a bonus
/// track of Midnight Radio
pub fn add_catalog(ctx: &Context) -> Result<()> {
    let name = "The Night Owls";
    let track = |id: &str, title: &str, disc, track| SourceTrack {
        id: id.to_string(),
        title: title.to_string(),
        artists: vec![name.to_string()],
        disc,
        track,
        duration_ms: 200_000,
        explicit: Some(false),
        isrc: None,
    };
    let releases = [
        SourceAlbum {
            title: "Midnight Radio (Deluxe Edition)".to_string(),
            artist: name.to_string(),
            kind: AlbumKind::Album,
            date: Some("2019-10-04".to_string()),
            label: None,
            genres: Vec::new(),
            cover_url: None,
            tracks: vec![
                track("1", "Signal Lost", 1, 1),
                track("2", "Static Dreams", 2, 3),
            ],
        },
        SourceAlbum {
            title: "Daybreak".to_string(),
            artist: name.to_string(),
            kind: AlbumKind::Single,
            date: Some("2025-03-07".to_string()),
            label: None,
            genres: vec!["Indie Rock".to_string()],
            cover_url: None,
            tracks: vec![
                track("3", "Daybreak", 1, 1),
                track("4", "Morning Call", 1, 2),
            ],
        },
    ];
    let mut changes = Changes::default();
    for release in &releases {
        import_album(
            &ctx.database,
            &ctx.covers,
            &ctx.scanner,
            &mut changes,
            "SAMPLE_TRACK_ID",
            release,
        )?;
    }
    refresh_albums(&ctx.database, &changes)?;
    refresh_artists(&ctx.database)
}

/// An image with a gradient from a color to black
pub fn cover(color: [u8; 3]) -> Result<Vec<u8>> {
    const SIZE: u32 = 640;
    let pixels = (0..SIZE * SIZE)
        .flat_map(|index| {
            let light = 2 * SIZE - index % SIZE - index / SIZE;
            let [r, g, b] = color.map(|value| (u32::from(value) * light / (2 * SIZE)) as u8);
            [r, g, b, 255]
        })
        .collect();
    let bitmap = image::Bitmap::new(SIZE, SIZE, pixels)?;
    Ok(image::encode(&bitmap, image::Format::Jpeg)?)
}

/// An MP3 file with ID3v2.4 text frames and a front cover
pub fn mp3(tags: &[(&str, &str)], picture: Option<&[u8]>) -> Vec<u8> {
    const UTF_8: u8 = 3;
    let mut frames = Vec::new();
    let mut add_frame = |id: &str, data: &[u8]| {
        frames.extend(id.as_bytes());
        frames.extend(syncsafe(data.len()));
        frames.extend([0, 0]);
        frames.extend(data);
    };
    for (id, text) in tags {
        add_frame(id, &[&[UTF_8], text.as_bytes()].concat());
    }
    if let Some(picture) = picture {
        add_frame("APIC", &[b"\x00image/jpeg\0\x03\0", picture].concat());
    }
    [
        b"ID3\x04\0\0",
        syncsafe(frames.len()).as_slice(),
        &frames,
        TONE_MP3,
    ]
    .concat()
}

/// A size in 4 bytes of 7 bits
const fn syncsafe(size: usize) -> [u8; 4] {
    [
        (size >> 21 & 0x7f) as u8,
        (size >> 14 & 0x7f) as u8,
        (size >> 7 & 0x7f) as u8,
        (size & 0x7f) as u8,
    ]
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::TestLibrary;

    #[test]
    fn test_library() {
        let library = TestLibrary::new();
        let ctx = &library.ctx;
        write_library(&ctx.music_path()).unwrap();
        ctx.scan(false).unwrap();
        assert!(ctx.scanner.status().errors.is_empty());

        let count = |query: &str| ctx.database.query_some::<i64>(query, ()).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM tracks"), 20);
        assert_eq!(count("SELECT COUNT(*) FROM albums"), 6);
        assert_eq!(
            count("SELECT COUNT(*) FROM albums WHERE cover_id IS NULL"),
            1
        );
        assert_eq!(count("SELECT COUNT(*) FROM albums WHERE kind = 0"), 3);
        assert_eq!(count("SELECT COUNT(*) FROM tracks WHERE explicit = 1"), 1);
        assert_eq!(count("SELECT MAX(disc) FROM tracks"), 2);
        assert_eq!(count("SELECT COUNT(DISTINCT codec) FROM tracks"), 4);

        add_catalog(ctx).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM tracks WHERE catalog = 1"), 3);
        assert_eq!(count("SELECT COUNT(*) FROM albums"), 7);
        assert_eq!(count("SELECT COUNT(*) FROM albums WHERE kind = 2"), 3);
    }
}
