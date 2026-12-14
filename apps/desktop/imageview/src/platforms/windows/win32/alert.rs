/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The alerts of the classic view: a task dialog with the title as its main instruction from
//! Windows Vista on, and a message box on Windows XP.

use std::ptr::null;

use windows_strings::{w, wide};

use super::headers::*;

newer_imports! {
    "comctl32" in "comctl32.dll" fn TaskDialogIndirect(
        config: *const TASKDIALOGCONFIG,
        button: *mut i32,
        radio: *mut i32,
        verification: *mut BOOL,
    ) -> i32 = E_NOTIMPL;
}

// The identifiers of the Save and Don't Save buttons.
const SAVE: i32 = 100;
const DONT_SAVE: i32 = 101;

/// Shows an alert modal to a window, which asks to save the changes or tells about an error.
/// Returns 1 to save, 2 not to save, and 0 to cancel or close.
pub(super) fn show(window: HWND, title: &str, description: &str, save: bool) -> i32 {
    let (caption, instruction, content) = (w!("ImageView"), wide(title), wide(description));
    let labels = [wide("&Save"), wide("Do&n't Save")];
    let buttons = [SAVE, DONT_SAVE].map(|id| TASKDIALOG_BUTTON {
        nButtonID: id,
        pszButtonText: labels[(id - SAVE) as usize].as_ptr(),
    });
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: window,
        hInstance: std::ptr::null_mut(),
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: if save {
            TDCBF_CANCEL_BUTTON
        } else {
            TDCBF_OK_BUTTON
        },
        pszWindowTitle: caption.as_ptr(),
        pszMainIcon: if save { TD_WARNING_ICON } else { TD_ERROR_ICON },
        pszMainInstruction: instruction.as_ptr(),
        pszContent: content.as_ptr(),
        cButtons: if save { buttons.len() as u32 } else { 0 },
        pButtons: buttons.as_ptr(),
        nDefaultButton: if save { SAVE } else { IDOK },
        cRadioButtons: 0,
        pRadioButtons: null(),
        nDefaultRadioButton: 0,
        pszVerificationText: null(),
        pszExpandedInformation: null(),
        pszExpandedControlText: null(),
        pszCollapsedControlText: null(),
        pszFooterIcon: null(),
        pszFooter: null(),
        pfCallback: null(),
        lpCallbackData: 0,
        cxWidth: 0,
    };
    let mut button = 0;
    // SAFETY: The configuration and its strings live through the modal call.
    let result = unsafe {
        TaskDialogIndirect(
            &config,
            &mut button,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if result >= 0 {
        return match button {
            SAVE => 1,
            DONT_SAVE => 2,
            _ => 0,
        };
    }
    // Windows XP has no task dialogs, its message box answers Yes to save and No not to.
    let text = wide(&format!("{title}\n\n{description}"));
    let kind = if save {
        MB_YESNOCANCEL | MB_ICONWARNING
    } else {
        MB_OK | MB_ICONERROR
    };
    // SAFETY: The strings live through the modal call.
    match unsafe { MessageBoxW(window, text.as_ptr(), caption.as_ptr(), kind) } {
        IDYES if save => 1,
        IDNO if save => 2,
        _ => 0,
    }
}
