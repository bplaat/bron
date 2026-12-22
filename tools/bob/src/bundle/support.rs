/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path};
use std::process::exit;

/// Prints an error and stops
pub(crate) fn fail(message: &str) -> ! {
    eprintln!("{message}");
    exit(1);
}

pub(crate) fn check_file_name(value: &str, description: &str) {
    let mut components = Path::new(value).components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        fail(&format!("{description} must be a file name: {value}"));
    }
}

/// Copies a file to a file or directory that may not exist yet
pub(crate) fn copy_file(source: &str, destination: &str) {
    if let Some(parent) = Path::new(destination).parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| fail(&format!("Can't create {}: {error}", parent.display())));
    }
    fs::copy(source, destination)
        .unwrap_or_else(|error| fail(&format!("Can't copy {source} to {destination}: {error}")));
}

pub(crate) fn remove_path_if_exists(path: &str) {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return,
        Err(error) => panic!("Failed to inspect {path}: {error}"),
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path).unwrap_or_else(|error| panic!("Failed to remove {path}: {error}"));
    } else {
        fs::remove_file(path).unwrap_or_else(|error| panic!("Failed to remove {path}: {error}"));
    }
}
