/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

pub use crate::transpiler::Transpiler;

pub(crate) mod transpiler;
mod types;
mod utils;

/// A C23 build with GCC or Clang: Clang instead of MSVC on Windows, unless `CC` selects another compiler
pub fn c_build(target: &str) -> cc::Build {
    let mut build = cc::Build::new();
    if std::env::var_os("CC").is_none() && target.ends_with("msvc") {
        build.compiler("clang");
    }
    build.std("c23");
    build
}
