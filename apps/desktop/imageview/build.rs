/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("README.md")]

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_BUNDLE");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS not set");
    let target_vendor =
        std::env::var("CARGO_CFG_TARGET_VENDOR").expect("CARGO_CFG_TARGET_VENDOR not set");

    if target_os == "macos" && std::env::var_os("CARGO_BUNDLE").is_none() {
        build_utils::macos::embed_info_plist("meta/macos/Info.plist");
    }

    if target_vendor != "apple" && target_os != "windows" {
        build_utils::link_libraries(
            &build_utils::search_dirs(),
            &["gtk-3", "gdk-3", "cairo", "gobject-2.0", "glib-2.0"],
        );
    }

    if target_os == "windows" {
        build_utils::windows::compile_application(
            "ImageView",
            "ImageView",
            "Copyright © 2026 Bastiaan van der Plaat",
            "meta/windows/icon.ico",
            &[
                ("meta/windows/file-types/apng.ico", "2"),
                ("meta/windows/file-types/bmp.ico", "3"),
                ("meta/windows/file-types/gif.ico", "4"),
                ("meta/windows/file-types/icns.ico", "5"),
                ("meta/windows/file-types/ico.ico", "6"),
                ("meta/windows/file-types/jpeg2000.ico", "7"),
                ("meta/windows/file-types/jpeg.ico", "8"),
                ("meta/windows/file-types/netpbm.ico", "9"),
                ("meta/windows/file-types/png.ico", "10"),
                ("meta/windows/file-types/qoi.ico", "11"),
                ("meta/windows/file-types/svg.ico", "12"),
                ("meta/windows/file-types/tga.ico", "13"),
                ("meta/windows/file-types/tiff.ico", "14"),
                ("meta/windows/file-types/tinyvg.ico", "15"),
                ("meta/windows/file-types/webp.ico", "16"),
            ],
        )
        .expect("failed to compile Windows resources");
    }
}
