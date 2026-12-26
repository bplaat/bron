/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../bassiemusic/README.md")]

use std::env;
use std::path::PathBuf;

fn main() {
    // Generate openapi file
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    openapi_generator::generate_schemas_build(
        "../bassiemusic/openapi.yaml",
        out_dir.join("api.rs"),
        openapi_generator::Generator::Rust,
    );
    openapi_generator::generate_schemas_build(
        "../bassiemusic/openapi.yaml",
        "../bassiemusic/web/src-gen/api.ts",
        openapi_generator::Generator::TypeScript,
    );

    build_utils::npm_build(
        "../../..",
        "../bassiemusic/web",
        if cfg!(debug_assertions) {
            "build-debug"
        } else {
            "build-release"
        },
    );
}
