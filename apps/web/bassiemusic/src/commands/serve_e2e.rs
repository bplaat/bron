/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bassiemusic::{e2e, router};
use small_web_framework::commands::Command;

pub(crate) fn command() -> Command {
    Command::new(
        "serve-e2e",
        "Start the HTTP server with an in-memory database and music for the E2E tests",
    )
    .run(|_| {
        small_web_framework::serve(small_web_framework::bind(true), router(e2e::context()?));
        Ok(())
    })
}
