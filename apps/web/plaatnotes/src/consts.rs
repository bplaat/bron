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

// Number of days after which drops are deleted
pub(crate) const DROP_EXPIRY_DAYS: u64 = 7;

// Most bytes of a device name
pub(crate) const DEVICE_NAME_MAX_LENGTH: usize = 128;

// Most bytes of a push token
pub(crate) const PUSH_TOKEN_MAX_LENGTH: usize = 4096;

// Most bytes of a drop file name
pub(crate) const DROP_NAME_MAX_LENGTH: usize = 255;

// Most bytes of a drop text (64 KiB)
pub(crate) const DROP_TEXT_MAX_LENGTH: usize = 64 * 1024;

// Most bytes of the drops a user sent that didn't expire yet (1 GiB)
pub(crate) const DROPS_MAX_TOTAL_SIZE: i64 = 1024 * 1024 * 1024;
