/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Saves the running input when it crashes, runs too long or allocates too much.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use std::{fs, process, thread};

struct State {
    artifacts: PathBuf,
    rerun: String,
    start: Instant,
}

static STATE: OnceLock<State> = OnceLock::new();
static CURRENT: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// Milliseconds after the start plus one at which the running input began, zero when idle.
static BEGAN: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    STATE
        .get()
        .map_or(0, |state| state.start.elapsed().as_millis() as u64 + 1)
}

/// Starts the watchdog that reports an input running longer than `timeout`.
pub(crate) fn start(artifacts: PathBuf, rerun: String, timeout: Duration) {
    if STATE
        .set(State {
            artifacts,
            rerun,
            start: Instant::now(),
        })
        .is_err()
    {
        return;
    }
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(250));
            let began = BEGAN.load(Ordering::Relaxed);
            if began != 0 && now().saturating_sub(began) > timeout.as_millis() as u64 {
                eprintln!("timeout: an input ran longer than {}s", timeout.as_secs());
                report_current("timeout");
                process::exit(1);
            }
        }
    });
}

/// Marks `input` as the running input.
pub(crate) fn begin(input: &[u8]) {
    if let Ok(mut current) = CURRENT.lock() {
        current.clear();
        current.extend_from_slice(input);
    }
    BEGAN.store(now(), Ordering::Relaxed);
}

/// Marks that no input is running.
pub(crate) fn end() {
    BEGAN.store(0, Ordering::Relaxed);
}

/// Saves the running input as an artifact of `kind`.
pub(crate) fn report_current(kind: &str) {
    let input = CURRENT
        .try_lock()
        .map(|current| current.clone())
        .unwrap_or_default();
    report(kind, &input);
}

/// Saves `input` as an artifact of `kind` and tells how to run it again.
pub(crate) fn report(kind: &str, input: &[u8]) {
    let Some(state) = STATE.get() else {
        return;
    };
    // FNV-1a names identical inputs the same
    let hash = input.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let path = state.artifacts.join(format!("{kind}-{hash:016x}"));
    match fs::create_dir_all(&state.artifacts).and_then(|()| fs::write(&path, input)) {
        Ok(()) => eprintln!(
            "{kind}: saved {} byte input, run it again with:\n    {} {}",
            input.len(),
            state.rerun,
            path.display()
        ),
        Err(error) => eprintln!("{kind}: can't save input to {}: {error}", path.display()),
    }
}
