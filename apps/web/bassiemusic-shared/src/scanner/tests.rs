/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;

use crate::database::{all, change, find};
use crate::models::{ItemType, Track};
use crate::samples::{cover, mp3};
use crate::test_utils::{Client, TestLibrary};
use crate::user_data::{Like, changes_since, save_like};

const VISIBLE: &str = "SELECT COUNT(*) FROM tracks WHERE missing_at IS NULL";

fn like(library: &TestLibrary, client: &Client, item_type: ItemType, item_id: uuid::Uuid) {
    change(&library.ctx.database, |db, revisions| {
        let like = Like {
            item_type,
            item_id,
            liked: true,
            updated_at: revisions.now,
        };
        save_like(db, revisions, client.user.id, like)
    })
    .unwrap();
}

#[test]
fn test_unchanged_files_get_no_revision() {
    let library = TestLibrary::with_music();
    assert_eq!(library.count("SELECT COUNT(*) FROM tracks"), 3);
    assert_eq!(library.count("SELECT COUNT(*) FROM albums"), 2);
    assert_eq!(library.count("SELECT COUNT(*) FROM artists"), 2);
    let status = library.ctx.scanner.status();
    assert!(!status.scanning && status.last_scan_at.is_some());
    assert_eq!((status.scanned_files, status.total_files), (3, 3));

    let revision = library.revision();
    library.scan();
    library.ctx.scan(true).unwrap();
    assert_eq!(library.revision(), revision);

    // Only the changed track, not its album
    library.write_track("Alpha/1.mp3", "Alpha", "First", 1, "One again");
    library.scan();
    assert_eq!(library.revision(), revision + 1);
    assert_eq!(library.count("SELECT COUNT(*) FROM tracks"), 3);
}

#[test]
fn test_moved_and_retagged_files_keep_their_id() {
    let library = TestLibrary::with_music();
    let id = library.id("tracks", "One");
    library.rename("Alpha/1.mp3", "New folder/renamed.mp3");
    library.scan();
    assert_eq!(library.id("tracks", "One"), id);
    assert_eq!(library.count(VISIBLE), 3);

    library.write_track("New folder/renamed.mp3", "Alpha", "First", 1, "Uno");
    library.scan();
    assert_eq!(library.id("tracks", "Uno"), id);
    assert_eq!(library.count("SELECT COUNT(*) FROM tracks"), 3);

    // Two copies are two tracks, and moving both keeps both
    let folder = library.ctx.music_path();
    fs::copy(
        folder.join("New folder/renamed.mp3"),
        folder.join("copy.mp3"),
    )
    .unwrap();
    library.scan();
    assert_eq!(library.count(VISIBLE), 4);
    library.rename("New folder/renamed.mp3", "a.mp3");
    library.rename("copy.mp3", "b.mp3");
    library.scan();
    assert_eq!(library.count("SELECT COUNT(*) FROM tracks"), 4);
    assert_eq!(library.count(VISIBLE), 4);
}

#[test]
fn test_missing_files_come_back() {
    let library = TestLibrary::with_music();
    let id = library.id("tracks", "Three");
    let album_id = library.id("albums", "Second");
    library.rename("Beta/1.mp3", ".hidden.mp3");
    library.scan();
    assert_eq!(library.count(VISIBLE), 2);
    let revision = library.revision();
    library.scan();
    assert_eq!(library.revision(), revision);

    library.rename(".hidden.mp3", "Beta/1.mp3");
    library.scan();
    assert_eq!(library.count(VISIBLE), 3);
    assert_eq!(library.id("tracks", "Three"), id);
    assert_eq!(library.id("albums", "Second"), album_id);

    // Forgotten with everything that only it had
    library.remove("Beta/1.mp3");
    library.scan();
    library.ctx.forget_missing().unwrap();
    assert_eq!(library.count("SELECT COUNT(*) FROM tracks"), 2);
    assert_eq!(library.count("SELECT COUNT(*) FROM albums"), 1);
    assert_eq!(library.count("SELECT COUNT(*) FROM artists"), 1);
    assert_eq!(library.count("SELECT COUNT(*) FROM deletions"), 3);
}

#[test]
fn test_empty_or_gone_folder_hides_nothing() {
    let library = TestLibrary::with_music();
    let folder = library.ctx.music_path();
    let mounted = folder.with_file_name("mounted");
    fs::rename(&folder, &mounted).unwrap();
    assert!(library.ctx.scan(false).is_err());
    let status = library.ctx.scanner.status();
    assert!(!status.scanning && status.errors.len() == 1);
    assert_eq!(library.count(VISIBLE), 3);

    fs::create_dir(&folder).unwrap();
    library.scan();
    assert_eq!(library.count(VISIBLE), 3);

    fs::remove_dir(&folder).unwrap();
    fs::rename(&mounted, &folder).unwrap();
    let revision = library.revision();
    library.scan();
    assert_eq!(library.revision(), revision);
}

#[test]
fn test_broken_files_do_not_stop_a_scan() {
    let library = TestLibrary::with_music();
    let id = library.id("tracks", "One");
    // Broken new files, and a file that breaks and keeps its row
    library.write("Alpha/0.m4a", b"not music");
    library.write("Alpha/0.webm", b"not music");
    library.write("Alpha/1.mp3", b"");
    library.write("Alpha/cover.png", b"not an image");
    library.write_track("Gamma/1.mp3", "Gamma", "Third", 1, "Four");
    library.scan();
    let mut errors = library
        .ctx
        .scanner
        .status()
        .errors
        .into_iter()
        .map(|error| error.path)
        .collect::<Vec<_>>();
    errors.sort();
    assert_eq!(
        errors,
        [
            "Alpha/0.m4a",
            "Alpha/0.webm",
            "Alpha/1.mp3",
            "Alpha/cover.png"
        ]
    );
    assert_eq!(library.count(VISIBLE), 4);
    assert_eq!(library.id("tracks", "One"), id);
}

#[test]
fn test_file_that_is_still_being_copied() {
    use super::Scan;
    use super::walk::Walk;

    let library = TestLibrary::with_music();
    let music_path = library.ctx.music_path();
    let walk = Walk::new(&music_path).unwrap();
    library.write("Alpha/1.mp3", mp3(&[("TIT2", "Longer than before")], None));
    let scan = Scan {
        scanner: &library.ctx.scanner,
        database: &library.ctx.database,
        covers: &library.ctx.covers,
        music_path: &music_path,
        full: false,
    };
    assert_eq!(walk.tracks[0].path, "Alpha/1.mp3");
    assert!(scan.read_file(&walk.tracks[0]).unwrap().is_none());
    assert!(scan.read_file(&walk.tracks[1]).unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn test_links_and_unreadable_folders() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let library = TestLibrary::with_music();
    let folder = library.ctx.music_path();
    let outside = folder.with_file_name("outside");
    fs::create_dir(&outside).unwrap();
    let linked = mp3(&[("TIT2", "Linked"), ("TPE1", "Gamma")], None);
    fs::write(outside.join("1.mp3"), linked).unwrap();
    symlink(&folder, folder.join("Alpha/loop")).unwrap();
    symlink(folder.join("Beta"), folder.join("0 Beta")).unwrap();
    symlink(&outside, folder.join("outside")).unwrap();
    symlink(folder.join("nothing"), folder.join("broken.mp3")).unwrap();
    library.scan();
    assert!(library.ctx.scanner.status().errors.is_empty());
    assert_eq!(library.count(VISIBLE), 4);
    // The real folder is used, not the link to it
    assert_eq!(
        library.count("SELECT COUNT(*) FROM tracks WHERE path = 'Beta/1.mp3'"),
        1
    );

    // The tracks in a folder that can't be read are not missing
    let set_mode = |mode| {
        fs::set_permissions(folder.join("Beta"), fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode(0o000);
    // Root can read everything
    if fs::read_dir(folder.join("Beta")).is_err() {
        library.scan();
        assert!(!library.ctx.scanner.status().errors.is_empty());
        assert_eq!(library.count(VISIBLE), 4);
    }
    set_mode(0o755);
}

// Other systems do not have these names
#[cfg(target_os = "linux")]
#[test]
fn test_names_that_are_not_utf_8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let library = TestLibrary::with_music();
    let name = OsStr::from_bytes(b"caf\xe9.mp3");
    fs::write(library.ctx.music_path().join(name), mp3(&[], None)).unwrap();
    library.scan();
    assert_eq!(library.ctx.scanner.status().errors.len(), 1);
    assert_eq!(library.count(VISIBLE), 3);
}

#[test]
fn test_album_that_is_retagged_track_by_track() {
    let library = TestLibrary::with_music();
    let client = Client::new(&library.ctx);
    let old_album = library.id("albums", "First");
    like(&library, &client, ItemType::Album, old_album);
    let old_artist = library.id("artists", "Alpha");
    like(&library, &client, ItemType::Artist, old_artist);

    // Both albums exist while the user is busy
    let (artist, album) = ("Alpha Band", "First (Remastered)");
    library.write_track("Alpha/1.mp3", artist, album, 1, "One");
    library.scan();
    assert_eq!(library.count("SELECT COUNT(*) FROM albums"), 3);
    assert_eq!(library.id("albums", "First"), old_album);

    // The old one goes away with its last track, and the new one gets the likes
    library.write_track("Alpha/2.mp3", artist, album, 2, "Two");
    library.scan();
    assert_eq!(library.count("SELECT COUNT(*) FROM albums"), 2);
    assert_eq!(library.count("SELECT COUNT(*) FROM artists"), 2);
    assert_eq!(library.count("SELECT COUNT(*) FROM deletions"), 2);
    assert_eq!(library.count("SELECT COUNT(*) FROM tracks"), 3);
    let liked = changes_since(&library.ctx.database, client.user.id, 0)
        .unwrap()
        .likes
        .into_iter()
        .map(|like| like.item_id)
        .collect::<Vec<_>>();
    assert_eq!(liked.len(), 2);
    assert!(liked.contains(&library.id("albums", album)));
    assert!(liked.contains(&library.id("artists", artist)));
}

#[test]
fn test_names_for_missing_tags() {
    let library = TestLibrary::new();
    library.write("Folder/07 Song.mp3", mp3(&[], None));
    // Another spelling is the same album
    for (path, artist, album) in [
        ("Various/1.mp3", "Someone", "Hits"),
        ("Various/2.mp3", "Another", "HITS!"),
    ] {
        let tags = [("TPE1", artist), ("TALB", album), ("TCMP", "1")];
        library.write(path, mp3(&tags, None));
    }
    library.scan();
    assert_eq!(library.count("SELECT COUNT(*) FROM albums"), 2);
    library.id("tracks", "07 Song");
    library.id("albums", "Folder");
    library.id("artists", "Unknown Artist");
    library.id("artists", "Various Artists");
    assert_eq!(
        library.count("SELECT COUNT(*) FROM albums WHERE compilation = 1"),
        1
    );
    assert_eq!(
        library.count("SELECT COUNT(*) FROM tracks WHERE disc = 1 AND track = 0"),
        3
    );
}

#[test]
fn test_covers() {
    let library = TestLibrary::with_music();
    let cover_id = |table: &str, name: &str| {
        library
            .ctx
            .database
            .query_some::<Option<String>>(
                format!("SELECT cover_id FROM {table} WHERE id = ?"),
                library.id(table, name),
            )
            .unwrap()
    };
    assert_eq!(cover_id("albums", "First"), None);

    // The picture in a file, then an image in the folder, then a better one
    let picture = cover([255, 0, 0]).unwrap();
    let tags = [
        ("TPE1", "Alpha"),
        ("TALB", "First"),
        ("TRCK", "2"),
        ("TIT2", "Two"),
    ];
    library.write("Alpha/2.mp3", mp3(&tags, Some(&picture)));
    library.scan();
    let embedded = cover_id("albums", "First");
    assert!(embedded.is_some());
    assert_eq!(cover_id("artists", "Alpha"), embedded);
    library.write("Alpha/folder.jpg", cover([0, 255, 0]).unwrap());
    library.scan();
    let folder = cover_id("albums", "First");
    assert_ne!(folder, embedded);
    library.write("Alpha/Cover.JPG", cover([0, 0, 255]).unwrap());
    library.scan();
    let better = cover_id("albums", "First");
    assert_ne!(better, folder);
    assert_eq!(cover_id("tracks", "Two"), embedded);
    let revision = library.revision();
    library.scan();
    assert_eq!(library.revision(), revision);

    // The image of an artist is in the parent folder of its albums
    library.rename("Alpha/1.mp3", "Alpha/First/1.mp3");
    library.write("Alpha/artist.jpg", cover([9, 9, 9]).unwrap());
    library.scan();
    let artist = cover_id("artists", "Alpha");
    assert!(artist.is_some() && artist != better);

    // Without the images the picture is used again, and the unused files are deleted
    for name in ["Cover.JPG", "folder.jpg", "artist.jpg"] {
        library.remove(&format!("Alpha/{name}"));
    }
    library.scan();
    assert_eq!(cover_id("albums", "First"), embedded);
    assert_eq!(cover_id("artists", "Alpha"), embedded);
    let is_kept = |id: Option<String>| {
        let id = id.unwrap();
        library.ctx.covers.open(&id, None).unwrap().is_some()
    };
    assert!(is_kept(embedded));
    assert!(!is_kept(folder) && !is_kept(better) && !is_kept(artist));
}

#[test]
fn test_unfinished_scan_is_repaired() {
    let library = TestLibrary::with_music();
    library
        .ctx
        .database
        .execute_script(
            "UPDATE albums SET sort_artist = '';
            INSERT INTO settings (key, value) VALUES ('scan_unfinished', '1')",
        )
        .unwrap();
    library.scan();
    assert_eq!(
        library.count("SELECT COUNT(*) FROM albums WHERE sort_artist = ''"),
        0
    );
    assert_eq!(
        library.count("SELECT COUNT(*) FROM settings WHERE key = 'scan_unfinished'"),
        0
    );
}

#[test]
fn test_tracks_of_a_connected_server() {
    // The desktop app gives tracks of the server a row without path
    let library = TestLibrary::with_music();
    let database = &library.ctx.database;
    database
        .execute_script("UPDATE tracks SET remote = 1, path = NULL WHERE title = 'One'")
        .unwrap();
    let id = library.id("tracks", "One");
    library.scan();
    let track = find::<Track>(database, id).unwrap().unwrap();
    assert_eq!(track.path.as_deref(), Some("Alpha/1.mp3"));

    // A download that the user changed is not a download anymore
    let is_downloaded = || find::<Track>(database, id).unwrap().unwrap().downloaded;
    database
        .execute_script("UPDATE tracks SET downloaded = 1 WHERE title = 'One'")
        .unwrap();
    library.ctx.scan(true).unwrap();
    assert!(is_downloaded());
    library.write(
        "Alpha/1.mp3",
        [
            fs::read(library.ctx.music_path().join("Alpha/1.mp3")).unwrap(),
            vec![0],
        ]
        .concat(),
    );
    library.scan();
    assert!(!is_downloaded());

    // It is still on the server when the file is gone
    library.remove("Alpha/1.mp3");
    library.scan();
    let track = find::<Track>(database, id).unwrap().unwrap();
    assert_eq!((track.path, track.missing_at), (None, None));
}

#[test]
fn test_covers_of_a_connected_server_are_kept() {
    let library = TestLibrary::with_music();
    let database = &library.ctx.database;
    database
        .execute_script(
            "UPDATE tracks SET remote = 1 WHERE title IN ('One', 'Two');
            UPDATE albums SET cover_id = 'server';
            UPDATE artists SET cover_id = 'server'",
        )
        .unwrap();
    library.ctx.scan(true).unwrap();
    let query = "SELECT cover_id FROM";
    let cover = |table: &str| {
        all::<Option<String>>(database, format!("{query} {table} ORDER BY search"), ()).unwrap()
    };
    let expected = [Some("server".to_string()), None];
    assert_eq!(cover("albums"), expected);
    assert_eq!(cover("artists"), expected);
}

#[test]
fn test_paused_scan_waits() {
    let library = TestLibrary::with_music();
    library.write_track("Gamma/1.mp3", "Gamma", "Third", 1, "Four");
    let count = "SELECT COUNT(*) FROM tracks";
    let paused = library.ctx.scanner.pause();
    std::thread::scope(|scope| {
        scope.spawn(|| library.scan());
        while !library.ctx.scanner.status().scanning {
            std::thread::yield_now();
        }
        assert_eq!(library.count(count), 3);
        drop(paused);
    });
    assert_eq!(library.count(count), 4);
}

#[test]
fn test_names_of_files_without_tags() {
    let library = TestLibrary::new();
    let no_tags = |path: &str| library.write(path, mp3(&[], None));
    no_tags("Mixes/Tom Misch - Live [X_1cgHy4M7E].mp3");
    no_tags("Maxo - Skyriser - 3 - Tears In The Wind.mp3");
    no_tags("Mixes/02 - Intro.mp3");
    // A tag means that the name is not needed
    library.write("Alpha - Name.mp3", mp3(&[("TIT2", "Tag")], None));
    library.scan();
    let details = |title: &str| {
        let id = library.id("tracks", title);
        library
            .ctx
            .database
            .query_some::<(String, String, i64)>(
                "SELECT t.artist, a.title, t.track FROM tracks t JOIN albums a ON a.id = t.album_id WHERE t.id = ?",
                id,
            )
            .unwrap()
    };
    let row = |artist: &str, album: &str, track| (artist.to_string(), album.to_string(), track);
    assert_eq!(details("Live"), row("Tom Misch", "Mixes", 0));
    assert_eq!(details("Tears In The Wind"), row("Maxo", "Skyriser", 3));
    assert_eq!(details("Intro"), row("Unknown Artist", "Mixes", 2));
    assert_eq!(details("Tag"), row("Unknown Artist", "music", 0));
}
