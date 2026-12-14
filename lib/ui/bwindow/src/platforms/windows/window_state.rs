/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::{env, mem, slice};

use windows_strings::{wide, wide_literal};

use super::event_loop::with_app_id;
use super::headers::*;
use super::{registry_value, set_registry_value};

/// `HKEY_CURRENT_USER\Software\<organization>\<application>\Window`, next to the values of the
/// preferences crate, or the executable name without an app id
fn window_key() -> Vec<u16> {
    let application = with_app_id(|app_id| match app_id {
        Some(app_id) => format!("{}\\{}", app_id.organization, app_id.application),
        None => env::current_exe()
            .ok()
            .and_then(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "bwindow".to_owned()),
    });
    wide(&format!("Software\\{application}\\Window"))
}

/// Restores the window placement saved by [`save_window_state`], returns whether one was applied
pub(super) unsafe fn restore_window_state(hwnd: HWND) -> bool {
    let mut window_placement: WINDOWPLACEMENT = unsafe { mem::zeroed() };
    let data = unsafe {
        slice::from_raw_parts_mut(
            (&raw mut window_placement).cast::<u8>(),
            size_of::<WINDOWPLACEMENT>(),
        )
    };
    if !registry_value(
        HKEY_CURRENT_USER,
        &window_key(),
        wide_literal!("Placement"),
        REG_BINARY,
        data,
    ) {
        return false;
    }
    window_placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    window_placement.showCmd = restored_show_command(&window_placement);
    unsafe { SetWindowPlacement(hwnd, &window_placement) };
    true
}

/// A window closed while minimized opens again as it was before it was minimized
const fn restored_show_command(placement: &WINDOWPLACEMENT) -> u32 {
    match placement.showCmd as i32 {
        SW_SHOWMINIMIZED | SW_MINIMIZE | SW_SHOWMINNOACTIVE
            if placement.flags & WPF_RESTORETOMAXIMIZED != 0 =>
        {
            SW_SHOWMAXIMIZED as u32
        }
        SW_SHOWMINIMIZED | SW_MINIMIZE | SW_SHOWMINNOACTIVE => SW_SHOWNORMAL as u32,
        _ => placement.showCmd,
    }
}

/// Writes the window's current placement to the registry
pub(super) fn save_window_state(hwnd: HWND) {
    let mut window_placement: WINDOWPLACEMENT = unsafe { mem::zeroed() };
    window_placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    if unsafe { GetWindowPlacement(hwnd, &mut window_placement) } == 0 {
        return;
    }
    let data = unsafe {
        slice::from_raw_parts(
            (&raw const window_placement).cast::<u8>(),
            size_of::<WINDOWPLACEMENT>(),
        )
    };
    set_registry_value(
        HKEY_CURRENT_USER,
        &window_key(),
        wide_literal!("Placement"),
        REG_BINARY,
        data,
    );
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimized_windows_restore_to_their_previous_state() {
        let placement = |show: i32, flags: u32| WINDOWPLACEMENT {
            showCmd: show as u32,
            flags,
            ..unsafe { mem::zeroed() }
        };
        assert_eq!(
            restored_show_command(&placement(SW_SHOWMINIMIZED, 0)),
            SW_SHOWNORMAL as u32
        );
        assert_eq!(
            restored_show_command(&placement(SW_SHOWMINIMIZED, WPF_RESTORETOMAXIMIZED)),
            SW_SHOWMAXIMIZED as u32
        );
        assert_eq!(
            restored_show_command(&placement(SW_SHOWMAXIMIZED, 0)),
            SW_SHOWMAXIMIZED as u32
        );
    }
}
