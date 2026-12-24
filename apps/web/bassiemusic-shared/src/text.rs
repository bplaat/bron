/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Text to match, sort and search music with, and safe file names.

use crate::models::{Album, Track};

/// Join the parts of an identity, see docs/architecture.md
pub fn identity(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| {
            let lowercase = part.to_lowercase();
            let letters = keep_alphanumeric(&lowercase);
            if letters.is_empty() {
                lowercase
            } else {
                letters
            }
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// The identity of a title without the versions behind it, like `Title (Remastered 2009)`,
/// `Title [Live]` or `Title - Single`, to match other releases of the same music
pub fn base_identity(title: &str) -> String {
    let mut base = title.trim();
    loop {
        let stripped = if let Some(rest) = base.strip_suffix(')') {
            rest.rsplit_once(" (").map(|(start, _)| start)
        } else if let Some(rest) = base.strip_suffix(']') {
            rest.rsplit_once(" [").map(|(start, _)| start)
        } else {
            base.rsplit_once(" - ").map(|(start, _)| start)
        };
        match stripped.map(str::trim_end) {
            Some(stripped) if !keep_alphanumeric(stripped).is_empty() => base = stripped,
            _ => break,
        }
    }
    identity(&[base])
}

/// Text to sort by: lowercase, without accents, leading punctuation and English article
pub fn sort_key(text: &str) -> String {
    let folded = fold(text);
    let folded = folded.trim();
    let start = folded.trim_start_matches(|c: char| !c.is_alphanumeric());
    let start = if start.is_empty() { folded } else { start };
    ["the ", "a ", "an "]
        .iter()
        .find_map(|article| start.strip_prefix(article))
        .unwrap_or(start)
        .to_string()
}

/// Text to search in: lowercase, without accents and punctuation. Words with only punctuation are
/// kept.
pub fn search_text(text: &str) -> String {
    fold(text)
        .split_whitespace()
        .map(|word| {
            let letters = keep_alphanumeric(word);
            if letters.is_empty() {
                word.to_string()
            } else {
                letters
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Path to save a track at with the extension of its file, relative to a music folder, like
/// `Artist/Album/Artist - Album - 01 - Title.m4a`. The disc is before the track number when the
/// album has more than one.
pub fn track_file_name(track: &Track, album: &Album, album_artist: &str) -> String {
    let artist = escape_file_name(album_artist);
    let title = escape_file_name(&album.title);
    let number = match (track.disc_total.unwrap_or(1).max(track.disc), track.track) {
        (_, 0) => String::new(),
        (..=1, number) => format!("{number:02} - "),
        (_, number) => format!("{}-{number:02} - ", track.disc),
    };
    let file = format!(
        "{artist} - {title} - {number}{}",
        escape_file_name(&track.title)
    );
    // Folders and files can be at most 255 bytes, with room for the extension, ` (2)` and `.part`
    let file = truncate(&file, 230);
    let extension = track.path.as_deref().and_then(file_extension);
    let extension = extension.unwrap_or_else(|| track.codec.extension().to_string());
    format!("{artist}/{title}/{file}.{extension}")
}

/// Whether a path of another computer is a file inside a music folder that can be saved on every
/// system, like the ones of [`track_file_name`]
pub fn is_safe_path(path: &str) -> bool {
    path.split('/').all(|name| {
        !name.is_empty()
            && name.len() <= 255
            && !name.starts_with('.')
            && !name.ends_with(['.', ' '])
            && !name.contains(is_reserved_char)
            && !is_windows_device(name)
    })
}

/// The lowercase extension of a path
pub(crate) fn file_extension(path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
}

fn keep_alphanumeric(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Make a name safe as a file or folder on every system
fn escape_file_name(name: &str) -> String {
    let name = name.replace(is_reserved_char, "_").trim().to_string();
    // Names starting with a dot are hidden, and Windows drops trailing dots and spaces
    let name = match name.strip_prefix('.') {
        Some(rest) => format!("_{rest}"),
        None => name,
    };
    match truncate(&name, 100).trim_end_matches(['.', ' ']) {
        "" => "_".to_string(),
        name if is_windows_device(name) => format!("_{name}"),
        name => name.to_string(),
    }
}

const fn is_reserved_char(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
}

fn is_windows_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or(name).trim_end();
    let name = name.to_ascii_uppercase();
    matches!(name.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|port| {
            name.strip_prefix(port)
                .is_some_and(|number| match number.as_bytes() {
                    [b'1'..=b'9'] => true,
                    // Also with a superscript digit
                    _ => matches!(number, "\u{b9}" | "\u{b2}" | "\u{b3}"),
                })
        })
}

fn truncate(text: &str, max_bytes: usize) -> &str {
    &text[..text.floor_char_boundary(max_bytes)]
}

/// Lowercase text and replace the accented Latin letters by plain ones
fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        folded.push_str(match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ď' | 'đ' | 'ð' => "d",
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' | 'ħ' => "h",
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ǐ' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ǒ' => "o",
            'œ' => "oe",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
            'ß' => "ss",
            'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
            'þ' => "th",
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ǔ' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            // Combining accents
            '\u{300}'..='\u{36f}' => "",
            _ => {
                folded.push(c);
                continue;
            }
        });
    }
    folded
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Codec;

    #[test]
    fn test_identity() {
        let cases = include_str!("../tests/identities.json");
        for case in serde_json::from_str::<Vec<serde_json::Value>>(cases).unwrap() {
            let parts = case["parts"].as_array().unwrap();
            let parts = parts.iter().map(|part| part.as_str().unwrap());
            assert_eq!(identity(&parts.collect::<Vec<_>>()), case["identity"]);
        }
    }

    #[test]
    fn test_base_identity() {
        for (title, expected) in [
            ("Title", "title"),
            ("Title (Remastered 2009)", "title"),
            ("Title (feat. Other) [Live]", "title"),
            ("Title - Single", "title"),
            ("Title - 2011 Remaster (Deluxe)", "title"),
            (
                "(What's the Story) Morning Glory?",
                "whatsthestorymorningglory",
            ),
            ("- (Minus)", "minus"),
            ("Song 2 - Part 1 - Live", "song2"),
        ] {
            assert_eq!(base_identity(title), expected, "{title}");
        }
    }

    #[test]
    fn test_sort_key() {
        for (text, expected) in [
            ("The Beatles", "beatles"),
            ("A", "a"),
            ("Ángel", "angel"),
            ("\"Heroes\"", "heroes\""),
            ("!!!", "!!!"),
            ("Theory", "theory"),
        ] {
            assert_eq!(sort_key(text), expected);
        }
    }

    #[test]
    fn test_search_text() {
        let cases = include_str!("../tests/search-texts.json");
        for case in serde_json::from_str::<Vec<serde_json::Value>>(cases).unwrap() {
            assert_eq!(search_text(case["text"].as_str().unwrap()), case["search"]);
        }
    }

    #[test]
    fn test_track_file_name() {
        let album = Album {
            title: "Album?".to_string(),
            ..Default::default()
        };
        let mut track = Track {
            title: "Title.".to_string(),
            track: 1,
            codec: Codec::Aac,
            ..Default::default()
        };
        assert_eq!(
            track_file_name(&track, &album, "AC/DC"),
            "AC_DC/Album_/AC_DC - Album_ - 01 - Title.m4a"
        );
        track.disc = 2;
        assert_eq!(
            track_file_name(&track, &album, "../.."),
            "_._/Album_/_._ - Album_ - 2-01 - Title.m4a"
        );
        track.track = 0;
        track.codec = Codec::Opus;
        assert_eq!(
            track_file_name(&track, &album, "con"),
            "_con/Album_/_con - Album_ - Title.opus"
        );
        assert!(is_safe_path(&track_file_name(&track, &album, "Con.fusion")));
        track.path = Some("folder.x/File.WEBM".to_string());
        assert_eq!(
            track_file_name(&track, &album, "a"),
            "a/Album_/a - Album_ - Title.webm"
        );
        track.title = "é".repeat(400);
        let name = track_file_name(&track, &album, "...");
        assert!(is_safe_path(&name));
        assert!(name.starts_with("_/Album_/"), "{name}");
        assert!(name.split('/').all(|part| part.len() <= 240));
    }

    #[test]
    fn test_is_safe_path() {
        for path in [
            "a.mp3",
            "AC_DC/Back In Black/01 - H\u{e9}lls.m4a",
            "a/b..c/d.ogg",
        ] {
            assert!(is_safe_path(path), "{path}");
        }
        for path in [
            "",
            "/etc/passwd",
            "a//b.mp3",
            "../a.mp3",
            "a/../b.mp3",
            "a/./b.mp3",
            "a/.hidden",
            "a/b/",
            "C:/a.mp3",
            "a\\b.mp3",
            "a\0.mp3",
            "a?.mp3",
            "a./b.mp3",
            "a /b.mp3",
            "con/a.mp3",
            "a/NUL.mp3",
            "a/com1 .mp3",
            "a/lpt\u{b2}.mp3",
            &"a".repeat(256),
        ] {
            assert!(!is_safe_path(path), "{path}");
        }
    }
}
