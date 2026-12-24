/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::scanner::{ScanError, parent};

/// The extensions of music files
pub const AUDIO_EXTENSIONS: [&str; 6] = ["mp3", "m4a", "ogg", "oga", "opus", "webm"];
const IMAGE_EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];
const COVER_NAMES: [&str; 3] = ["cover", "folder", "front"];
const ARTIST_NAME: &str = "artist";

// MARK: File
/// A file in the music folder, its size and modified time tell whether it changed
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct File {
    pub path: String,
    pub size: i64,
    pub modified_at: i64,
}

impl File {
    pub(super) fn new(path: String, metadata: &Metadata) -> Self {
        let modified = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok());
        Self {
            path,
            size: metadata.len() as i64,
            modified_at: modified.map_or(0, |modified| modified.as_millis() as i64),
        }
    }
}

// MARK: Walk
/// All the files in the music folder that matter
#[derive(Default)]
pub(super) struct Walk {
    pub tracks: Vec<File>,
    pub images: Vec<File>,
    pub errors: Vec<ScanError>,
    // Folders and files that could not be read, their rows are left alone
    unreadable: Vec<String>,
}

impl Walk {
    /// Find the files, symbolic links to folders are followed after all the real folders so that
    /// those are never skipped for a link to them
    pub(super) fn new(root: &Path) -> io::Result<Self> {
        let mut walk = Self::default();
        let mut visited = HashSet::new();
        let mut folders = vec![(String::new(), root.to_path_buf())];
        let mut links = BTreeMap::new();
        while let Some((path, folder)) = folders.pop().or_else(|| links.pop_first()) {
            let result = folder.canonicalize().and_then(|target| {
                if visited.insert(target) {
                    walk.read_folder(&folder, &path, &mut folders, &mut links)
                } else {
                    Ok(())
                }
            });
            if let Err(error) = result {
                if path.is_empty() {
                    return Err(error);
                }
                walk.unreadable(path, &error);
            }
        }
        walk.tracks.sort_by(|a, b| a.path.cmp(&b.path));
        walk.images.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(walk)
    }

    /// Whether the file could still be there, although it was not found
    pub(super) fn is_unreadable(&self, path: &str) -> bool {
        self.unreadable.iter().any(|unreadable| {
            path.strip_prefix(unreadable.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    fn unreadable(&mut self, path: String, error: &io::Error) {
        // Deleted in the meantime, or a link to nothing
        if error.kind() == io::ErrorKind::NotFound {
            return;
        }
        self.errors.push(ScanError {
            path: path.clone(),
            message: error.to_string(),
        });
        self.unreadable.push(path);
    }

    fn read_folder(
        &mut self,
        folder: &Path,
        folder_path: &str,
        folders: &mut Vec<(String, PathBuf)>,
        links: &mut BTreeMap<String, PathBuf>,
    ) -> io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name();
            if name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let Some(name) = name.to_str() else {
                self.errors.push(ScanError {
                    path: format!("{folder_path}/{}", name.display()),
                    message: "name is not valid UTF-8".to_string(),
                });
                continue;
            };
            let path = if folder_path.is_empty() {
                name.to_string()
            } else {
                format!("{folder_path}/{name}")
            };
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                folders.push((path, entry.path()));
                continue;
            }
            let is_track = has_extension(name, &AUDIO_EXTENSIONS);
            let is_image = image_rank(name, true).or(image_rank(name, false)).is_some();
            if !is_track && !is_image && !file_type.is_symlink() {
                continue;
            }
            // This follows links
            let metadata = match fs::metadata(entry.path()) {
                Ok(metadata) => metadata,
                Err(error) => {
                    self.unreadable(path, &error);
                    continue;
                }
            };
            if metadata.is_dir() {
                links.insert(path, entry.path());
            } else if metadata.is_file() && is_track {
                self.tracks.push(File::new(path, &metadata));
            } else if metadata.is_file() && is_image {
                self.images.push(File::new(path, &metadata));
            }
        }
        Ok(())
    }
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        extensions
            .iter()
            .any(|other| extension.eq_ignore_ascii_case(other))
    })
}

/// The priority of an image as the cover of the albums in its folder, or of the artist whose albums
/// are in its folder. Lower is better, none is not a cover.
pub(super) fn image_rank(path: &str, is_artist: bool) -> Option<usize> {
    let name = path.strip_prefix(parent(path)).unwrap_or(path);
    let (name, extension) = name.trim_start_matches('/').rsplit_once('.')?;
    let position = |names: &[&str], name: &str| {
        names
            .iter()
            .position(|other| name.eq_ignore_ascii_case(other))
    };
    let extension = position(&IMAGE_EXTENSIONS, extension)?;
    let name = if is_artist {
        position(&[ARTIST_NAME], name)?
    } else {
        position(&COVER_NAMES, name)?
    };
    Some(name * IMAGE_EXTENSIONS.len() + extension)
}
