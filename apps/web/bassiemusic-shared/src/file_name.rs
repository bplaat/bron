/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Reading the name of a file without tags, see docs/architecture.md of the server.

/// What the name of a file tells about its track
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct FileNameTags {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub disc: Option<u32>,
    pub track: Option<u32>,
    pub title: String,
}

/// Read the name of a file without its extension. Only forms that are clear are split, in every
/// other form the whole name is the title.
pub(crate) fn parse(name: &str) -> FileNameTags {
    let name = without_video_id(name.trim());
    let parts = name
        .replace(" \u{2013} ", " - ")
        .split(" - ")
        .map(|part| part.trim().to_string())
        .collect::<Vec<_>>();
    if parts.iter().all(|part| !part.is_empty()) {
        match parts.as_slice() {
            [number, title] if let Some((disc, track)) = position(number) => {
                return FileNameTags {
                    disc,
                    track: Some(track),
                    title: title.clone(),
                    ..Default::default()
                };
            }
            [artist, title] => {
                return FileNameTags {
                    artist: Some(artist.clone()),
                    title: title.clone(),
                    ..Default::default()
                };
            }
            [artist, album, number, title] if let Some((disc, track)) = position(number) => {
                return FileNameTags {
                    artist: Some(artist.clone()),
                    album: Some(album.clone()),
                    disc,
                    track: Some(track),
                    title: title.clone(),
                };
            }
            [_] => {
                if let Some((number, title)) = name.split_once(". ")
                    && let Some((disc, track)) = position(number)
                {
                    return FileNameTags {
                        disc,
                        track: Some(track),
                        title: title.trim().to_string(),
                        ..Default::default()
                    };
                }
            }
            _ => {}
        }
    }
    FileNameTags {
        title: name.to_string(),
        ..Default::default()
    }
}

/// A track number like `01`, or `1-01` with the disc. A year is an artist or album.
fn position(text: &str) -> Option<(Option<u32>, u32)> {
    let number = |text: &str| {
        ((1..=3).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| text.parse().ok())
            .flatten()
    };
    match text.split_once('-') {
        Some((disc, track)) => Some((Some(number(disc)?), number(track)?)),
        None => Some((None, number(text)?)),
    }
}

/// The name without the id that YouTube downloaders put at its end, like ` [K1ZAX8ZC1SQ]`
fn without_video_id(name: &str) -> &str {
    name.strip_suffix(']')
        .and_then(|name| name.rsplit_once(" ["))
        .filter(|(rest, id)| {
            !rest.trim().is_empty()
                && id.len() == 11
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
        .map_or(name, |(rest, _)| rest.trim_end())
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        name: String,
        tags: Tags,
    }

    #[derive(Deserialize)]
    struct Tags {
        artist: Option<String>,
        album: Option<String>,
        disc: Option<u32>,
        track: Option<u32>,
        title: String,
    }

    #[test]
    fn test_shared_cases() {
        let cases = include_str!("../tests/file-names.json");
        for Case { name, tags } in serde_json::from_str::<Vec<Case>>(cases).unwrap() {
            let expected = FileNameTags {
                artist: tags.artist,
                album: tags.album,
                disc: tags.disc,
                track: tags.track,
                title: tags.title,
            };
            assert_eq!(parse(name.rsplit_once('.').unwrap().0), expected, "{name}");
        }
    }
}
