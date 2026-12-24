/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bassiemusic::context::library_from_env;
use small_web_framework::commands::Command;

pub(crate) fn command() -> Command {
    Command::new(
        "scan",
        "Scan the music folder, also while the server is running",
    )
    .flag("full", "Also read the files that did not change")
    .run(|args| library_from_env()?.scan(args.flag("full")))
}
