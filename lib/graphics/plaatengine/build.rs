/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Sets the `console` cfg for the Wii and the Wii U and compiles the shaders of the selected
//! backend: WGSL for webgpu, Latte assembly for GX2, the fixed function backends have none.

use std::path::Path;

#[allow(unreachable_pub, reason = "shared with the Wii U programs")]
#[path = "../../../tools/wiiu-toolchain/build.rs"]
mod wiiu;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(console)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if matches!(os.as_str(), "wii" | "wiiu") {
        println!("cargo::rustc-cfg=console");
    }
    match os.as_str() {
        "wii" => {}
        "wiiu" => {
            wiiu::assemble_shader(
                Path::new("../../../target/wiiu-toolchain"),
                Path::new("src/render/gx2/shader.vsh"),
                Path::new("src/render/gx2/shader.psh"),
            );
        }
        _ if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("winxp") => {}
        _ => bwebgpu_shader_build::Builder::new()
            .shader("plaatengine.wgsl", "src/render/plaatengine.wgsl")
            .compile()
            .expect("failed to compile shaders"),
    }
}
