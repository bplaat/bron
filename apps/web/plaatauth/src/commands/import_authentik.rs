/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::commands::Command;

use crate::context::Context;
use crate::import;

pub(crate) fn command() -> Command {
    Command::new(
        "import-authentik",
        "Import an Authentik export into an empty database",
    )
    .arg("path", "Authentik export file")
    .run(|args| {
        let ctx = Context::from_env()?;
        println!("{}", import::run(args.value("path"), &ctx.database)?);
        Ok(())
    })
}
