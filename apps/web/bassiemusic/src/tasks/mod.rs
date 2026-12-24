/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Work in the background.

use std::time::Duration;
use std::{io, thread};

use crate::context::Context;

/// Scan the music folder now and after every interval, or only now without an interval
pub fn start_scan_task(ctx: Context, interval: Option<Duration>) -> io::Result<()> {
    thread::Builder::new()
        .name("scan".to_string())
        .spawn(move || {
            loop {
                if let Err(error) = ctx.library.scan(false) {
                    log::error!("Scan failed: {error:#}");
                }
                let Some(interval) = interval else {
                    break;
                };
                thread::sleep(interval);
            }
        })?;
    Ok(())
}

/// Download and load the DB-IP database, which tells where sessions are
pub fn start_ip_database_task(ctx: Context, path: String) -> io::Result<()> {
    thread::Builder::new()
        .name("ip-database".to_string())
        .spawn(move || ctx.auth.load_ip_database(&path))?;
    Ok(())
}
