/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::thread;
use std::time::Duration;

use anyhow::Result;

/// Run a task once on its own named thread
pub fn spawn_task(name: &str, task: impl FnOnce() + Send + 'static) {
    thread::Builder::new()
        .name(name.to_string())
        .spawn(task)
        .unwrap_or_else(|_| panic!("Failed to spawn {name} thread"));
}

/// Run a task now and then every `interval` on its own named thread, logging its errors
pub fn spawn_periodic_task(
    name: &str,
    interval: Duration,
    task: impl Fn() -> Result<()> + Send + 'static,
) {
    let task_name = name.to_string();
    spawn_task(name, move || {
        loop {
            if let Err(err) = task() {
                log::error!("Task {task_name} failed: {err:#}");
            }
            thread::sleep(interval);
        }
    });
}
