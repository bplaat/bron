/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::commands::Command;

use crate::context::Context;
use crate::router;

pub(crate) fn command() -> Command {
    Command::new("serve", "Start the HTTP server").run(|_| {
        let ctx = Context::from_env()?;
        small_web_framework::serve(small_web_framework::bind(false), router(ctx));
        Ok(())
    })
}
