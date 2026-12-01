#!/usr/bin/env -S cargo +nightly-2026-11-14 -Zscript
---
[package]
name = "windows-examples"
edition = "2024"
---

/*
 * Copyright (c) 2020-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Assembles the Windows examples with NASM for x86 and x64.
//!
//! Usage: make.rs

use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    match make() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn make() -> Result {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources = fs::read_dir(dir)
        .map_err(|error| format!("can't read {}: {error}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "asm"))
        .collect::<Vec<_>>();
    sources.sort();
    sources.push(dir.join("redsquare/redsquare.asm"));
    for source in sources {
        assemble(&source, &[], "x86")?;
        assemble(&source, &["-DWIN64"], "x64")?;
    }
    Ok(())
}

/// Assembles a source to <name>-<arch>.exe next to it, in its directory so its includes resolve
fn assemble(source: &Path, defines: &[&str], arch: &str) -> Result {
    let name = source
        .file_stem()
        .expect("source has a name")
        .to_string_lossy();
    run(Command::new("nasm")
        .current_dir(source.parent().expect("source has a directory"))
        .args(defines)
        .args(["-f", "bin"])
        .arg(source.file_name().expect("source has a file name"))
        .arg("-o")
        .arg(source.with_file_name(format!("{name}-{arch}.exe"))))
}

fn run(command: &mut Command) -> Result {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{command:?} failed with {status}")),
        Err(error) => Err(format!("can't run {command:?}: {error}")),
    }
}
