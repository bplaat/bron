/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

mod cli;
mod downloader;
mod gui;
mod options;
mod services;
mod structs;
mod utils;

fn main() -> ExitCode {
    cli::cli().run()
}
