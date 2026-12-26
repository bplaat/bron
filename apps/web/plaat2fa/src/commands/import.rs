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
        "import",
        "Import the accounts of a 2FAuth or otpauth backup",
    )
    .arg("path", "2FAuth or otpauth backup file")
    .required_option(
        "email",
        "email",
        "Email of the user to import the accounts for",
    )
    .run(|args| {
        let ctx = Context::from_env()?;
        let count = imports::run(args.value("path"), args.value("email"), &ctx)?;
        println!("Imported {count} accounts");
        Ok(())
    })
}
