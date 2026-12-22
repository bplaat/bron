/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("README.md")]

use std::env;

use build_utils::{display_paths, find_library, link_library, require_symbol};

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS not set");
    if target_os == "macos" || target_os == "windows" {
        return;
    }

    let search_dirs = build_utils::search_dirs();
    let library = find_library(&search_dirs, "secret-1").unwrap_or_else(|| {
        panic!(
            "could not find the secret-1 runtime library; searched: {}",
            display_paths(&search_dirs)
        )
    });
    require_symbol(
        &library,
        b"secret_password_store_binary_sync",
        "keyring requires libsecret-1 0.19 or newer",
    );
    link_library(&library);
}
