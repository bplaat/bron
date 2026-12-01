/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]

use std::fs;
use std::path::Path;
use std::process::Command;

use wuhbtool::Options;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

#[test]
fn writes_wuhb_with_wuhbtool_arguments() {
    let fixtures = Path::new(FIXTURES);
    let output = std::env::temp_dir().join(format!("wuhbtool-cli-{}.wuhb", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_wuhbtool"))
        .arg(fixtures.join("program.rpx"))
        .arg(&output)
        .arg("--name=Test Program")
        .args(["--author", "Tester"])
        .arg(format!("--icon={}", fixtures.join("icon.png").display()))
        .arg(format!("--content={}", fixtures.join("content").display()))
        .status()
        .expect("run wuhbtool");
    assert!(status.success());
    let expected = wuhbtool::build(&Options {
        rpx: fixtures.join("program.rpx"),
        name: Some("Test Program".to_owned()),
        author: Some("Tester".to_owned()),
        icon: Some(fixtures.join("icon.png")),
        content: Some(fixtures.join("content")),
        ..Options::default()
    })
    .expect("build bundle");
    assert!(fs::read(&output).expect("read output") == expected.data);
    fs::remove_file(&output).expect("remove output");
}

#[test]
fn prints_help_without_arguments() {
    let output = Command::new(env!("CARGO_BIN_EXE_wuhbtool"))
        .output()
        .expect("run wuhbtool");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("Usage:"));
}

#[test]
fn reads_metadata_directory_and_honors_explicit_options() {
    let fixtures = Path::new(FIXTURES);
    let meta = std::env::temp_dir().join(format!("wuhbtool-meta-{}", std::process::id()));
    fs::create_dir_all(&meta).expect("create metadata directory");
    fs::write(
        meta.join("meta.ini"),
        b"[menu]\r\nlongname=Metadata Name\r\nshortname=Short\r\nauthor=Packager\r\n",
    )
    .expect("write metadata");
    fs::copy(fixtures.join("icon.png"), meta.join("icon.png")).expect("copy icon");
    let output = meta.join("test.wuhb");
    let rpx = fixtures.join("program.rpx");
    let status = Command::new(env!("CARGO_BIN_EXE_wuhbtool"))
        .arg(&rpx)
        .arg(&output)
        .arg("--name=Explicit Name")
        .arg("--meta")
        .arg(&meta)
        .status()
        .expect("run wuhbtool");
    assert!(status.success());
    let expected = wuhbtool::build(&Options {
        rpx,
        name: Some("Explicit Name".into()),
        short_name: Some("Short".into()),
        author: Some("Packager".into()),
        icon: Some(meta.join("icon.png")),
        ..Options::default()
    })
    .expect("build expected bundle");
    assert!(fs::read(output).expect("read output") == expected.data);
    fs::remove_dir_all(meta).expect("remove metadata directory");
}

#[test]
fn rejects_unknown_options() {
    let output = Command::new(env!("CARGO_BIN_EXE_wuhbtool"))
        .args(["a.rpx", "a.wuhb", "--color=red"])
        .output()
        .expect("run wuhbtool");
    assert!(!output.status.success());
}
