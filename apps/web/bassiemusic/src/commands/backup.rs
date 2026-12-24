/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bassiemusic_shared::database;
use small_web_framework::commands::Command;

pub(crate) fn command() -> Command {
    Command::new(
        "backup",
        "Write a copy of the database, also while the server is running",
    )
    .arg("path", "File to write the copy to")
    .run(|args| {
        let database = small_web_framework::data_path()?.join("database.db");
        database::backup(database, args.value("path"))
    })
}
