/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The commands of the command line, a command per file

use small_web_framework::commands::Command;

mod api;
mod backup;
mod import_spotify;
mod scan;
mod serve;
mod serve_e2e;

/// All commands, the first one runs without arguments
pub(crate) fn all() -> [Command; 6] {
    [
        serve::command(),
        serve_e2e::command(),
        scan::command(),
        backup::command(),
        import_spotify::command(),
        api::command(),
    ]
}
