/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use small_web_framework::spawn_periodic_task;

use crate::consts::TASK_RUNNER_INTERVAL_SECONDS;
use crate::context::Context;

pub(crate) mod clear_expired_drops;
pub(crate) mod clear_trashed_notes;

pub(crate) fn start_tasks(ctx: &Context) {
    let trash_ctx = ctx.clone();
    spawn_periodic_task(
        "trash-cleaner",
        Duration::from_secs(TASK_RUNNER_INTERVAL_SECONDS),
        move || clear_trashed_notes::run(&trash_ctx),
    );
    let drops_ctx = ctx.clone();
    spawn_periodic_task(
        "drops-cleaner",
        Duration::from_secs(TASK_RUNNER_INTERVAL_SECONDS),
        move || clear_expired_drops::run(&drops_ctx),
    );
}
