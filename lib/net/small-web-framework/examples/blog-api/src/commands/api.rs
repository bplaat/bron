/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::commands::{self, Command};

use crate::context::Context;
use crate::router;

pub(crate) fn command() -> Command {
    commands::api(|req, email| {
        let ctx = Context::from_env()?;
        commands::send_as_admin(&ctx.auth, &router(ctx.clone()), req, email)
    })
}
