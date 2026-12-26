/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]
#![allow(missing_docs)]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks)]
#![cfg_attr(test, allow(clippy::unwrap_used))]

pub use crate::buffer::*;
pub use crate::command::*;
pub use crate::device::*;
pub use crate::instance::*;
pub use crate::pipeline::*;
pub use crate::queue::*;
#[cfg(feature = "window")]
pub use crate::surface::*;
pub use crate::texture::*;
pub use crate::types::*;

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "openbsd",
    target_os = "netbsd",
    test
))]
mod allocation;
mod buffer;
mod command;
mod device;
mod instance;
mod pipeline;
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "platforms/metal/mod.rs"]
mod platform;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
#[path = "platforms/mod.rs"]
mod platform;
mod queue;
#[cfg(not(any(target_family = "wasm", target_vendor = "win7")))]
mod staging;
#[cfg(feature = "window")]
mod surface;
mod texture;
mod types;

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "windows",
    target_os = "android",
    target_family = "wasm"
)))]
compile_error!(
    "This crate supports macOS, iOS, Windows, Linux, the BSDs, Android and the web only"
);

#[cfg(not(any(feature = "image", feature = "window")))]
compile_error!("Enable the `image` feature, the `window` feature, or both");

#[derive(Debug)]
pub struct Error(pub(crate) String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

/// The WebGPU default `maxUniformBufferBindingSize`, the size every backend can bind.
const MAX_UNIFORM_BINDING_SIZE: u64 = 64 * 1024;

fn require(value: bool, message: &str) {
    assert!(value, "{message}");
}

#[macro_export]
macro_rules! include_wgsl {
    ($path:literal) => {
        include!(concat!(env!("OUT_DIR"), "/", $path, ".rs"))
    };
}

#[macro_export]
macro_rules! vertex_attr_array {
    ($($location:literal => $format:ident),* $(,)?) => {
        const {
            let mut offset = 0;
            let attributes = [$({
                let format = $crate::VertexFormat::$format;
                let attribute = $crate::VertexAttribute {
                    format,
                    offset,
                    shader_location: $location,
                };
                offset += format.size();
                attribute
            }),*];
            let _ = offset;
            attributes
        }
    };
}

// MARK: Tests
#[cfg(test)]
mod tests;
