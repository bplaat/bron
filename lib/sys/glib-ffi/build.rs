/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Links glib-2.0 and gobject-2.0 on the GTK platforms

use std::env;

use build_utils::{link_libraries, search_dirs};

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS not set");
    let target_vendor =
        env::var("CARGO_CFG_TARGET_VENDOR").expect("CARGO_CFG_TARGET_VENDOR not set");
    let target_family = env::var("CARGO_CFG_TARGET_FAMILY").unwrap_or_default();
    if target_vendor != "apple"
        && !matches!(target_os.as_str(), "windows" | "android")
        && !target_family.split(',').any(|family| family == "wasm")
    {
        link_libraries(&search_dirs(), &["glib-2.0", "gobject-2.0"]);
    }
}
