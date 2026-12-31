/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The commands of the command line, a command per file

use small_web_framework::commands::Command;

mod api;
mod create_user;
mod serve;

/// All commands, the first one runs without arguments
pub(crate) fn all() -> [Command; 3] {
    [serve::command(), create_user::command(), api::command()]
}
