/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::commands::Command;

use crate::context::Context;
use crate::router;

pub(crate) fn command() -> Command {
    Command::new(
        "serve-e2e",
        "Start the HTTP server with an in-memory test database for the E2E tests",
    )
    .run(|_| {
        let ctx = Context::with_test_database()?;
        ctx.auth.seed_e2e_users()?;
        small_web_framework::serve(small_web_framework::bind(true), router(ctx));
        Ok(())
    })
}
