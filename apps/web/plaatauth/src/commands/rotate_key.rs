/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::commands::Command;

use crate::context::Context;
use crate::keys::SigningKeys;

pub(crate) fn command() -> Command {
    Command::new(
        "rotate-key",
        "Add a new signing key, restart the server to use it",
    )
    .run(|_| {
        let ctx = Context::from_env()?;
        let kid = SigningKeys::rotate(&ctx.database)?;
        println!("Added signing key {kid}, restart the server to use it");
        Ok(())
    })
}
