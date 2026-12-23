/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::thread;

use crate::context::Context;

pub(crate) fn start_task_runner(ctx: Context, mmdb_path: String) {
    // Startup task: download and load the DB-IP database
    thread::Builder::new()
        .name("ip-database".to_string())
        .spawn(move || ctx.auth.load_ip_database(&mmdb_path))
        .expect("Failed to spawn IP database thread");
}
