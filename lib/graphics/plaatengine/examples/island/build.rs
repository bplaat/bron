/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Cooks the island assets and compiles its water shader into `OUT_DIR`.

fn main() {
    plaatengine::build::cook("assets");
    plaatengine::build::shaders(&["src/shaders/water.wgsl"]);
}
