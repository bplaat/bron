/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use std::fs;
use std::process::Command;

#[test]
fn compresses_and_decompresses_a_file() {
    let dir = tempfile::tempdir().expect("create test directory");
    let directory = dir.path();
    let source = directory.join("notes.txt");
    let compressed = directory.join("notes.txt.gz");
    fs::write(&source, b"hello world").expect("write input");

    let executable = env!("CARGO_BIN_EXE_gzip");
    assert!(
        Command::new(executable)
            .arg(&source)
            .status()
            .expect("run gzip")
            .success()
    );
    assert!(!source.exists());
    assert!(compressed.exists());

    fs::write(&source, b"existing file").expect("write destination");
    assert!(
        !Command::new(executable)
            .args(["-d"])
            .arg(&compressed)
            .output()
            .expect("run gzip -d")
            .status
            .success()
    );
    assert_eq!(
        fs::read(&source).expect("read existing file"),
        b"existing file"
    );
    assert!(compressed.exists());

    fs::remove_file(&source).expect("remove destination");
    assert!(
        Command::new(executable)
            .args(["-d"])
            .arg(&compressed)
            .status()
            .expect("run gzip -d")
            .success()
    );
    assert_eq!(fs::read(&source).expect("read output"), b"hello world");
    assert!(!compressed.exists());
}
