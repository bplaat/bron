/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Task runner interval in seconds (1 hour)
pub(crate) const TASK_RUNNER_INTERVAL_SECONDS: u64 = 60 * 60;

// Most bytes of a note title
pub(crate) const NOTE_TITLE_MAX_LENGTH: usize = 1024;

// Most bytes of a note body (128 KiB)
pub(crate) const NOTE_BODY_MAX_LENGTH: usize = 128 * 1024;

// Number of days after which trashed notes are permanently deleted
pub(crate) const TRASHED_NOTE_EXPIRY_DAYS: i64 = 30;
