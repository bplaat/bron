/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;
use std::time::Duration;

use anyhow::{Result, bail};
use bassiemusic::context::Context;
use bassiemusic::{router, tasks};
use small_web_framework::commands::Command;

const DEFAULT_SCAN_INTERVAL_MINUTES: u64 = 5;

pub(crate) fn command() -> Command {
    Command::new(
        "serve",
        "Start the HTTP server, which scans the music folder in the background",
    )
    .run(|_| {
        let ctx = Context::from_env()?;
        let interval = scan_interval()?;
        tasks::start_scan_task(
            ctx.clone(),
            (interval > 0).then(|| Duration::from_secs(interval * 60)),
        );
        let data_path = small_web_framework::data_path()?;
        ctx.auth
            .load_ip_database(data_path.join("dbip-city-lite.mmdb").display().to_string());
        small_web_framework::serve(small_web_framework::bind(false), router(ctx));
        Ok(())
    })
}

/// The minutes between the scans of `SCAN_INTERVAL`, 0 scans only on start
fn scan_interval() -> Result<u64> {
    match env::var("SCAN_INTERVAL") {
        Ok(value) if !value.is_empty() => match value.parse() {
            Ok(value) => Ok(value),
            Err(_) => bail!("SCAN_INTERVAL is not a valid number"),
        },
        _ => Ok(DEFAULT_SCAN_INTERVAL_MINUTES),
    }
}
