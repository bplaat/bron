/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::thread;
use std::time::Duration;

use crate::consts::TASK_RUNNER_INTERVAL_SECONDS;
use crate::context::Context;

pub(crate) mod clear_trashed_notes;

pub(crate) fn start_task_runner(ctx: Context, mmdb_path: String) {
    // Startup task: download and load the DB-IP database
    let auth = ctx.auth.clone();
    thread::Builder::new()
        .name("ip-database".to_string())
        .spawn(move || auth.load_ip_database(&mmdb_path))
        .expect("Failed to spawn IP database thread");

    // Background task: clear trashed notes
    thread::Builder::new()
        .name("trash-cleaner".to_string())
        .spawn(move || {
            loop {
                if let Err(e) = clear_trashed_notes::run(&ctx) {
                    log::error!("Failed to clear trashed notes: {e}");
                }
                thread::sleep(Duration::from_secs(TASK_RUNNER_INTERVAL_SECONDS));
            }
        })
        .expect("Failed to spawn trash cleaner thread");
}
