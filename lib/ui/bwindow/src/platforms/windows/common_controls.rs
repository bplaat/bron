/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Version 6 of the common controls, with visual styles. The application manifest that
//! build-utils embeds selects it; without any application manifest it is enabled at runtime from
//! an activation context of the manifest that Windows has for its shell from Windows XP on, so
//! the application manifest is recommended but optional.

use std::ffi::{CStr, c_void};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_strings::wide_literal as w;

use super::headers::*;

/// Loads a function of the common controls. Without an application manifest, it first enables
/// version 6 for the process.
pub(crate) fn proc(symbol: &CStr) -> *const c_void {
    static MODULE: OnceLock<usize> = OnceLock::new();
    let module = *MODULE.get_or_init(|| {
        // An application manifest decides the version; without one Windows gives version 5.82
        let module = load();
        if major_version(module) < 6 && set_process_context() {
            load()
        } else {
            module
        }
    });
    if module == 0 {
        return null();
    }
    // SAFETY: The module stays loaded and the symbol is null terminated.
    unsafe { GetProcAddress(module as HMODULE, symbol.as_ptr()) }
}

// Loads the comctl32.dll that the active activation context selects: only a load by bare name
// goes through it, a full path gets version 5.82 of the system directory. A module stays loaded
// for the rest of the process.
fn load() -> usize {
    // SAFETY: The name is null terminated.
    unsafe { LoadLibraryW(w!("comctl32.dll").as_ptr()) as usize }
}

fn major_version(module: usize) -> u32 {
    type DllGetVersion = unsafe extern "system" fn(*mut DLLVERSIONINFO) -> HRESULT;
    if module == 0 {
        return 0;
    }
    // SAFETY: The module is loaded and the symbol is null terminated.
    let get_version = unsafe { GetProcAddress(module as HMODULE, c"DllGetVersion".as_ptr()) };
    if get_version.is_null() {
        return 0;
    }
    let mut info = DLLVERSIONINFO {
        cbSize: size_of::<DLLVERSIONINFO>() as u32,
        dwMajorVersion: 0,
        dwMinorVersion: 0,
        dwBuildNumber: 0,
        dwPlatformID: 0,
    };
    // SAFETY: The export has this signature and the structure has its size set.
    let result =
        unsafe { std::mem::transmute::<*const c_void, DllGetVersion>(get_version)(&mut info) };
    if result >= 0 { info.dwMajorVersion } else { 0 }
}

// Makes an activation context of the shell manifest the process default, which fails when an
// application manifest already made one. The manifest is the plain file
// %windir%\WindowsShell.Manifest, with a dependency on version 6 of the common controls. The
// context stays alive for the rest of the process.
fn set_process_context() -> bool {
    let mut source = [0; 260];
    // SAFETY: The buffer holds the given number of characters.
    let length = unsafe { GetWindowsDirectoryW(source.as_mut_ptr(), source.len() as u32) } as usize;
    let name = w!("\\WindowsShell.Manifest");
    if length == 0 || length + name.len() > source.len() {
        return false;
    }
    source[length..length + name.len()].copy_from_slice(name);
    let context = ACTCTXW {
        cbSize: size_of::<ACTCTXW>() as u32,
        dwFlags: ACTCTX_FLAG_SET_PROCESS_DEFAULT,
        lpSource: source.as_ptr(),
        wProcessorArchitecture: 0,
        wLangId: 0,
        lpAssemblyDirectory: null(),
        lpResourceName: null(),
        lpApplicationName: null(),
        hModule: null_mut(),
    };
    // SAFETY: The structure and its path are valid for the call.
    unsafe { CreateActCtxW(&context) != INVALID_HANDLE_VALUE }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    // The test executable has no application manifest
    #[test]
    fn version_6_loads_without_an_application_manifest_on_every_thread() {
        let version = || {
            assert!(!proc(c"InitCommonControlsEx").is_null());
            major_version(load())
        };
        assert!(version() >= 6);
        assert!(std::thread::spawn(version).join().unwrap() >= 6);
    }
}
