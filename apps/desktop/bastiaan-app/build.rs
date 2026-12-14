/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Windows resources: the icon, version information and manifest. Links GTK on the other
//! desktop platforms.

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS not set");
    let target_vendor =
        std::env::var("CARGO_CFG_TARGET_VENDOR").expect("CARGO_CFG_TARGET_VENDOR not set");
    if target_vendor != "apple" && !matches!(target_os.as_str(), "windows" | "android") {
        build_utils::link_libraries(
            &build_utils::search_dirs(),
            &["gtk-3", "gdk-3", "cairo", "glib-2.0"],
        );
    }
    if target_os == "windows" {
        build_utils::windows::compile_application(
            "Bastiaan",
            "Bastiaan van der Plaat",
            "Copyright (c) 2026 Bastiaan van der Plaat",
            "meta/windows/icon.ico",
            &[],
        )
        .expect("failed to compile Windows resources");
    }
}
