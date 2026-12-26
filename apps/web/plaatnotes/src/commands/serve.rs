/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_web_framework::commands::Command;

use crate::context::Context;
use crate::{router, tasks};

pub(crate) fn command() -> Command {
    Command::new("serve", "Start the HTTP server").run(|_| {
        let ctx = Context::from_env()?;
        let data_path = small_web_framework::data_path()?;
        ctx.auth
            .load_ip_database(data_path.join("dbip-city-lite.mmdb").display().to_string());
        tasks::start_tasks(&ctx);
        small_web_framework::serve(small_web_framework::bind(false), router(ctx));
        Ok(())
    })
}
