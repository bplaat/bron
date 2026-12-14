/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [enable-ansi-support](https://crates.io/crates/enable-ansi-support) crate

use std::io::IsTerminal;

/// Enables ANSI escape code support for terminal output on Windows.
#[allow(unsafe_code)]
// Const-compatible on Unix, but calls non-const Win32 APIs on Windows.
#[allow(clippy::missing_const_for_fn)]
pub fn enable_ansi_support() -> Result<(), std::io::Error> {
    if !std::io::stdout().is_terminal() {
        return Ok(());
    }

    cfg_select! {
        unix => Ok(()),
        windows => {
            use std::os::windows::io::AsRawHandle;

            const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetConsoleMode(hConsoleHandle: *mut std::ffi::c_void, lpMode: *mut u32) -> i32;
                fn SetConsoleMode(hConsoleHandle: *mut std::ffi::c_void, dwMode: u32) -> i32;
            }

            let stdout = std::io::stdout().as_raw_handle();
            let mut mode: u32 = 0;
            // SAFETY: stdout is a console handle (it is a terminal); mode is a valid out-pointer.
            if unsafe { GetConsoleMode(stdout, &mut mode) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
            mode |= ENABLE_VIRTUAL_TERMINAL_PROCESSING;
            // SAFETY: stdout is a valid console handle and mode contains the original flags plus ENABLE_VIRTUAL_TERMINAL_PROCESSING.
            if unsafe { SetConsoleMode(stdout, mode) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        }
        _ => compile_error!("Unsupported platform"),
    }
}
