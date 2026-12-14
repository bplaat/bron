/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, HandleOrNull, OwnedHandle};
use std::ptr::null;

use windows_strings::{w, wide};

use crate::headers::*;

pub(crate) fn is_process_elevated() -> bool {
    let mut token = null::<c_void>().cast_mut();
    // SAFETY: `token` points to writable storage for the returned process-token
    // handle, and GetCurrentProcess returns a valid pseudo-handle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    // SAFETY: OpenProcessToken returned a token handle that nothing else owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };

    let mut elevation = TokenElevation {
        token_is_elevated: 0,
    };
    let mut returned = 0;
    // SAFETY: `token` was opened successfully, and `elevation` is writable storage
    // with the exact size passed to GetTokenInformation.
    let success = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TOKEN_ELEVATION_CLASS,
            (&raw mut elevation).cast(),
            size_of::<TokenElevation>() as u32,
            &mut returned,
        )
    } != 0;
    success && elevation.token_is_elevated != 0
}

pub(crate) fn wait_for_parent_if_requested() {
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == "--elevated-from" {
            let Some(process_id) = arguments
                .next()
                .and_then(|value| value.to_string_lossy().parse::<u32>().ok())
            else {
                return;
            };

            // SAFETY: OpenProcess returns either a valid owned handle or null.
            let parent =
                unsafe { HandleOrNull::from_raw_handle(OpenProcess(SYNCHRONIZE, 0, process_id)) };
            if let Ok(parent) = OwnedHandle::try_from(parent) {
                // SAFETY: `parent` is a valid process handle opened with SYNCHRONIZE access.
                _ = unsafe { WaitForSingleObject(parent.as_raw_handle(), INFINITE) };
            }
            return;
        }
    }
}

pub(crate) fn restart() -> io::Result<()> {
    let executable = std::env::current_exe()?;
    let operation = w!("runas");
    let executable = wide(&executable);
    let parameters = format!("--elevated-from {}", std::process::id());
    let parameters = wide(&parameters);

    let mut info = ShellExecuteInfoW {
        size: size_of::<ShellExecuteInfoW>() as u32,
        mask: 0,
        hwnd: null::<c_void>().cast_mut(),
        verb: operation.as_ptr(),
        file: executable.as_ptr(),
        parameters: parameters.as_ptr(),
        directory: null(),
        show: SW_SHOWNORMAL,
        instance: null::<c_void>().cast_mut(),
        id_list: null::<c_void>().cast_mut(),
        class: null(),
        class_key: null::<c_void>().cast_mut(),
        hot_key: 0,
        icon_or_monitor: null::<c_void>().cast_mut(),
        process: null::<c_void>().cast_mut(),
    };

    // SAFETY: `info` has the documented size and layout, and its UTF-16 buffers
    // are null-terminated and remain alive for the duration of the call.
    if unsafe { ShellExecuteExW(&raw mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // The elevated child waits for this process to exit before initializing its WebView2
    // environment, so the caller can close the window now.
    Ok(())
}
