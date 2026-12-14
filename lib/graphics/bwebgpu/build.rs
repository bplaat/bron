/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Links the GTK libraries of the Vulkan window surface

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
        && env::var_os("CARGO_FEATURE_WINDOW").is_some()
    {
        link_libraries(&search_dirs(), &["gtk-3", "gdk-3", "gobject-2.0", "cairo"]);
    }
}
