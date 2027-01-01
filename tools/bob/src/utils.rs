/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::path::{Path, PathBuf};
use std::process::exit;
use std::{fs, io};

use sha1::Sha1;

pub(crate) fn cache_dir() -> PathBuf {
    let project_dirs =
        directories::ProjectDirs::from_path(PathBuf::from("bob")).expect("Can't get dirs");
    project_dirs.cache_dir()
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;
    const GIB: u64 = MIB * 1024;
    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.2} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.2} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} bytes")
    }
}

/// A hash of contents for in a file name
pub(crate) fn short_hash(contents: &[u8]) -> String {
    Sha1::digest(contents)[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn write_file_when_different(path: &str, contents: &str) -> io::Result<()> {
    if let Ok(existing_contents) = fs::read_to_string(path)
        && existing_contents == contents
    {
        return Ok(());
    }

    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)?;
    Ok(())
}

/// The absolute path without symbolic links. On Windows it doesn't have the `\\?\` prefix, because
/// Cargo doesn't print that and compilers can't use it.
pub(crate) fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    let short = path
        .to_str()
        .and_then(|path| path.strip_prefix(r"\\?\"))
        .map(PathBuf::from);
    Ok(short.unwrap_or(path))
}

pub(crate) fn index_files(dir: &str) -> Vec<String> {
    let mut files = Vec::new();
    let entries = fs::read_dir(dir).unwrap_or_else(|_| {
        eprintln!("Can't read directory: {dir}");
        exit(1);
    });
    for entry in entries {
        let entry = entry.unwrap_or_else(|_| {
            eprintln!("Can't read directory: {dir}");
            exit(1);
        });
        let name = entry.file_name();
        if name == ".DS_Store" {
            continue;
        }
        // Paths have forward slashes on every platform
        let path = format!("{}/{}", dir.trim_end_matches('/'), name.to_string_lossy());
        if Path::new(&path).is_dir() {
            files.extend(index_files(&path));
        } else {
            files.push(path);
        }
    }
    files
}
