/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Builds the web app of the example

fn main() {
    build_utils::npm_build(
        "../../../../..",
        "web",
        if cfg!(debug_assertions) {
            "build-debug"
        } else {
            "build-release"
        },
    );
    // The web app bundles the petite-ui package, which npm_build doesn't watch
    println!("cargo:rerun-if-changed=../../../petite-ui/src");
}
