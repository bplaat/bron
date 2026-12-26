/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::commands::Command;

use crate::context::Context;
use crate::imports;

pub(crate) fn command() -> Command {
    Command::new(
        "import-google-keep",
        "Import notes from a Google Keep Takeout folder or zip",
    )
    .arg("path", "Google Keep Takeout folder or zip")
    .required_option(
        "email",
        "email",
        "Email of the user to import the notes for",
    )
    .run(|args| {
        let ctx = Context::from_env()?;
        imports::google_keep::run(args.value("path"), args.value("email"), &ctx)
    })
}
