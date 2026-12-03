/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind};
use std::path::{Component, Path};
use std::process::{Command, Stdio};

#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub(crate) fn cargo_build(path: &str) -> Command {
    cargo("build", path, true)
}

/// A Cargo command for the crate in `path` that reports its artifacts for [`cargo_artifact`].
pub(crate) fn cargo(subcommand: &str, path: &str, release: bool) -> Command {
    let mut command = Command::new("cargo");
    command.args([
        subcommand,
        "--manifest-path",
        &format!("{path}/Cargo.toml"),
        "--message-format=json-render-diagnostics",
    ]);
    if release {
        command.arg("--release");
    }
    // Lets build scripts skip work the bundle already does, like embedding Info.plist
    crate::assets::configure(&mut command);
    command
}

/// Run a [`cargo`] command, print its diagnostics, and return the path of the executable or
/// DLL of the Cargo target named `target`, which follows the profile and `CARGO_TARGET_DIR`.
pub(crate) fn cargo_artifact(command: &mut Command, target: &str, failure: &str) -> String {
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .expect("Failed to run cargo");
    let mut artifact = None;
    for line in BufReader::new(child.stdout.take().expect("Missing Cargo output")).lines() {
        let line = line.expect("Failed to read Cargo output");
        let message: serde_json::Value = serde_json::from_str(&line).expect("Invalid Cargo JSON");
        if message["reason"] == "compiler-message" {
            if let Some(rendered) = message["message"]["rendered"].as_str() {
                eprint!("{rendered}");
            }
        } else if message["reason"] == "compiler-artifact" && message["target"]["name"] == target {
            let library = message["filenames"].as_array().and_then(|files| {
                files
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .find(|file| file.ends_with(".dll"))
            });
            if let Some(path) = message["executable"].as_str().or(library) {
                artifact = Some(path.to_string());
            }
        }
    }
    assert!(
        child.wait().expect("Failed to wait for Cargo").success(),
        "{failure}"
    );
    artifact.unwrap_or_else(|| panic!("Cargo built no artifact for {target}"))
}

pub(crate) fn assert_file_name(value: &str, description: &str) {
    let mut components = Path::new(value).components();
    assert!(
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none(),
        "{description} must be a file name"
    );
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
