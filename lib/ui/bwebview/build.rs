/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("README.md")]

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use build_utils::{
    cfg_if_symbol, display_paths, find_library, library_has_symbol, link_libraries, link_library,
    require_symbol, search_dirs,
};
use sha2::Sha256;

const MINIBLINK_ARCHIVE_SHA256: &str =
    "6e0d1b6270be647bda1d0fc0be8a63e715622b168ffb93015c94d1659b3f6edc";

fn read_verified(path: &Path, expected_sha256: &str) -> Vec<u8> {
    let bytes = fs::read(path).expect("cannot read MiniBlink download");
    let checksum = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(
        checksum,
        expected_sha256,
        "MiniBlink checksum mismatch: {}",
        path.display()
    );
    bytes
}

// Only saves a download with the right checksum, the cache keeps it
fn download_verified(path: &Path, url: &str, expected_sha256: &str) -> Vec<u8> {
    if path.is_file() {
        return read_verified(path, expected_sha256);
    }
    assert!(
        env::var_os("BRON_OFFLINE").is_none_or(|value| value != "1"),
        "MiniBlink isn't cached in {} and BRON_OFFLINE=1 is set",
        path.display()
    );
    let directory = path.parent().expect("MiniBlink download has a parent");
    fs::create_dir_all(directory).expect("cannot create the MiniBlink download cache");
    let temporary =
        tempfile::NamedTempFile::new_in(directory).expect("cannot create MiniBlink download");
    let status = Command::new("curl")
        .args(["--fail", "--location", "--retry", "3", "--output"])
        .arg(temporary.path())
        .arg(url)
        .status()
        .expect("MiniBlink download requires curl");
    assert!(status.success(), "MiniBlink download failed: {url}");
    let bytes = read_verified(temporary.path(), expected_sha256);
    temporary
        .persist(path)
        .expect("cannot save MiniBlink download");
    bytes
}

/// Places MiniBlink next to the executables, which load it from their own folder.
fn install_miniblink() {
    println!("cargo::rerun-if-env-changed=BWEBVIEW_MINIBLINK_ARCHIVE");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    let dll = out.join("miniblink.dll");
    if !dll.is_file() {
        extract_miniblink(&dll);
    }
    // OUT_DIR is inside <profile>/build/
    let profile = out
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
        .expect("OUT_DIR is not inside a build folder");
    fs::copy(&dll, profile.join("miniblink.dll"))
        .expect("cannot copy MiniBlink next to the executables");
}

fn extract_miniblink(dll: &Path) {
    // Downloaded once to the repository's .cache/downloads/bwebview/miniblink/<sha256>/, which
    // outlives target/
    let archive = env::var_os("BWEBVIEW_MINIBLINK_ARCHIVE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../.cache/downloads/bwebview/miniblink")
                .join(MINIBLINK_ARCHIVE_SHA256)
                .join("miniblink-20231115.zip")
        });
    let bytes = download_verified(
        &archive,
        "https://github.com/weolar/miniblink49/releases/download/2023.11.15/miniblink-20231115.zip",
        MINIBLINK_ARCHIVE_SHA256,
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("invalid MiniBlink ZIP");
    let name = "release/miniblink_4975_x32.dll";
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .expect("invalid MiniBlink ZIP entry");
        if entry.name() == name {
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .expect("cannot extract MiniBlink");
            fs::write(dll, bytes).expect("cannot write MiniBlink DLL");
            return;
        }
    }
    panic!("MiniBlink archive does not contain {name}");
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(gtk3_20)");
    println!("cargo::rustc-check-cfg=cfg(gtk3_22)");
    let target_os = env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS not set");
    println!("cargo::rustc-check-cfg=cfg(webkit2gtk_4_1)");
    println!("cargo::rustc-check-cfg=cfg(webkit2gtk_4_0)");
    println!("cargo::rustc-check-cfg=cfg(webkit2gtk_4_0_jsc_glib)");
    if target_os == "android" {
        // The WebView callbacks are Java classes, embedded as dex and loaded at runtime.
        let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"));
        build_utils::android::compile_dex(
            Path::new("src/platforms/android"),
            &out_dir,
            build_utils::android::MIN_SDK,
        )
        .unwrap_or_else(|error| panic!("{error}"));
    }
    let target_vendor =
        env::var("CARGO_CFG_TARGET_VENDOR").expect("CARGO_CFG_TARGET_VENDOR not set");
    if target_os == "windows" && target_vendor == "winxp" {
        install_miniblink();
    }
    if target_vendor != "apple" && !matches!(target_os.as_str(), "windows" | "android") {
        let search_dirs = search_dirs();
        link_libraries(
            &search_dirs,
            &["gtk-3", "gdk-3", "gio-2.0", "gobject-2.0", "glib-2.0"],
        );
        cfg_if_symbol(
            &search_dirs,
            "gtk-3",
            b"gtk_file_chooser_native_new",
            "gtk3_20",
        );
        cfg_if_symbol(
            &search_dirs,
            "gdk-3",
            b"gdk_display_get_n_monitors",
            "gtk3_22",
        );
        if let Some(webkit) = find_library(&search_dirs, "webkit2gtk-4.1") {
            link_library(&webkit);
            link_libraries(&search_dirs, &["javascriptcoregtk-4.1", "soup-3.0"]);
            println!("cargo::rustc-cfg=webkit2gtk_4_1");
            // WebKitGTK 4.1 starts at 2.40 and therefore requires GTK 3.22.
            println!("cargo::rustc-cfg=gtk3_20");
            println!("cargo::rustc-cfg=gtk3_22");
        } else if let Some(webkit) = find_library(&search_dirs, "webkit2gtk-4.0") {
            // webkit_cookie_manager_get_cookies was added in WebKitGTK 2.20
            // and serves as a runtime-only minimum-version marker.
            require_symbol(
                &webkit,
                b"webkit_cookie_manager_get_cookies",
                "bwebview requires WebKitGTK 4.0 version 2.20 or newer",
            );
            link_library(&webkit);
            link_libraries(&search_dirs, &["javascriptcoregtk-4.0", "soup-2.4"]);
            if library_has_symbol(&webkit, b"webkit_javascript_result_get_js_value") {
                println!("cargo::rustc-cfg=webkit2gtk_4_0_jsc_glib");
            }
            println!("cargo::rustc-cfg=webkit2gtk_4_0");
        } else {
            panic!(
                "could not find the WebKitGTK runtime library (webkit2gtk-4.1 or webkit2gtk-4.0); searched: {}",
                display_paths(&search_dirs)
            );
        }
    }
}
