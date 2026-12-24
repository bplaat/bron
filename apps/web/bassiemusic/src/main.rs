/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::process::ExitCode;

mod commands;

fn main() -> ExitCode {
    small_web_framework::commands::cli("bassiemusic", env!("CARGO_PKG_VERSION"))
        .commands(commands::all())
        .run()
}
