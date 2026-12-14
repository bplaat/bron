/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("README.md")]

use std::env;

use build_utils::{link_libraries, search_dirs};

fn main() {
    let target = env::var("CARGO_CFG_TARGET_OS").expect("target OS");
    let vendor = env::var("CARGO_CFG_TARGET_VENDOR").expect("target vendor");
    let family = env::var("CARGO_CFG_TARGET_FAMILY").unwrap_or_default();
    if target == "windows" && env::var_os("CARGO_FEATURE_WINDOW").is_some() {
        // Window tests need common controls v6, which the bwindow event loop requires.
        build_utils::windows::compile_manifest("bcanvas").expect("Windows manifest");
    }
    if vendor != "apple"
        && !matches!(target.as_str(), "windows" | "android")
        && !family.split(',').any(|family| family == "wasm")
    {
        let search_dirs = search_dirs();
        link_libraries(&search_dirs, &["cairo", "pango-1.0", "pangocairo-1.0"]);
        if env::var_os("CARGO_FEATURE_WINDOW").is_some() {
            link_libraries(&search_dirs, &["gtk-3"]);
        }
    }
}
