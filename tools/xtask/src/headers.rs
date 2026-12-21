/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(unsafe_code)]

#[cfg(unix)]
use std::ffi::{c_int, c_long};

#[cfg(target_os = "linux")]
pub(crate) const SC_ARG_MAX: c_int = 0;
#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "openbsd",
    target_os = "netbsd"
))]
pub(crate) const SC_ARG_MAX: c_int = 1;

#[cfg(unix)]
unsafe extern "C" {
    pub(crate) fn sysconf(name: c_int) -> c_long;
}

#[cfg(windows)]
pub(crate) const INVALID_FILE_SIZE: u32 = u32::MAX;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    pub(crate) fn GetCompressedFileSizeW(file_name: *const u16, file_size_high: *mut u32) -> u32;
}
