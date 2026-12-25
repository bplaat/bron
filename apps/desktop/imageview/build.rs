/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("README.md")]

const FILE_TYPE_ICONS: [&str; 15] = [
    "apng", "bmp", "gif", "icns", "ico", "jpeg2000", "jpeg", "netpbm", "png", "qoi", "svg", "tga",
    "tiff", "tinyvg", "webp",
];

const TOOLBAR_ICONS: [&str; 24] = [
    "actual_size",
    "adjust",
    "crop",
    "done",
    "edit",
    "filters",
    "flip_horizontal",
    "flip_vertical",
    "info",
    "next",
    "open",
    "previous",
    "redo",
    "resize",
    "rotate_left",
    "rotate_right",
    "select_ellipse",
    "select_rectangle",
    "select_whole",
    "sidebar",
    "undo",
    "zoom_fit",
    "zoom_in",
    "zoom_out",
];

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
        // The file type icons are resources 100 and on, as the file types of its AppxManifest.xml and
        // installer.nsi name them, the toolbar icons of the classic view 200 and on, in the order
        // of its `Icon`.
        let mut icons = Vec::new();
        for (id, name) in (100..).zip(FILE_TYPE_ICONS) {
            icons.push((
                format!("meta/windows/file-types/{name}.ico"),
                id.to_string(),
            ));
        }
        if target_vendor == "winxp" || target_vendor == "win7" {
            for (id, name) in (200..).zip(TOOLBAR_ICONS) {
                icons.push((format!("meta/windows/toolbar/{name}.ico"), id.to_string()));
            }
        }
        let icons: Vec<_> = icons
            .iter()
            .map(|(path, id)| (path.as_str(), id.as_str()))
            .collect();
        build_utils::windows::compile_application(
            "ImageView",
            "ImageView",
            "Copyright © 2026 Bastiaan van der Plaat",
            "meta/windows/icon.ico",
            &icons,
        )
        .expect("failed to compile Windows resources");
    }
}
