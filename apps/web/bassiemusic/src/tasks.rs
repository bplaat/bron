/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Work in the background.

use std::time::Duration;

use small_web_framework::{spawn_periodic_task, spawn_task};

use crate::context::Context;

/// Scan the music folder now and after every interval, or only now without an interval. After each
/// scan the metadata of the new artists is looked up on its own thread, as that can take hours.
pub fn start_scan_task(ctx: Context, interval: Option<Duration>) {
    let scan = move || -> anyhow::Result<()> {
        ctx.library.scan(false)?;
        let library = ctx.library.clone();
        spawn_task("metadata", move || {
            if let Err(err) = library.sync_metadata() {
                log::error!("Task metadata failed: {err:#}");
            }
        });
        Ok(())
    };
    match interval {
        Some(interval) => spawn_periodic_task("scan", interval, scan),
        None => spawn_task("scan", move || {
            if let Err(err) = scan() {
                log::error!("Task scan failed: {err:#}");
            }
        }),
    }
}
