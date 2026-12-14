/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ptr::null_mut;

use windows_core::raw::ComPtr;

use super::headers::*;
use crate::WindowsProgressBarState;

/// The progress a window asked for, applied once its taskbar button exists
#[derive(Default)]
pub(super) struct ProgressBar {
    progress: Option<f32>,
    state: WindowsProgressBarState,
    taskbar: Option<ComPtr<ITaskbarList3>>,
}

impl ProgressBar {
    /// Stores the requested progress and shows it when the taskbar button is ready
    pub(super) fn set(
        &mut self,
        hwnd: HWND,
        progress: Option<f32>,
        state: WindowsProgressBarState,
    ) {
        self.progress = progress;
        self.state = state;
        self.apply(hwnd);
    }

    /// Shows the stored progress now that Explorer has created the taskbar button, which it
    /// creates again after it restarts
    pub(super) fn button_created(&mut self, hwnd: HWND) {
        self.taskbar = taskbar_list();
        self.apply(hwnd);
    }

    // Shows, updates or hides the taskbar button progress of the window
    fn apply(&self, hwnd: HWND) {
        let Some(taskbar) = &self.taskbar else {
            return;
        };
        let taskbar_state = match (self.progress, self.state) {
            (None, _) => 0,
            (Some(_), WindowsProgressBarState::Normal) => 2,
            (Some(_), WindowsProgressBarState::Error) => 4,
            (Some(_), WindowsProgressBarState::Paused) => 8,
            (Some(_), WindowsProgressBarState::Indeterminate) => 1,
        };
        unsafe {
            if let (Some(progress), false) = (
                self.progress,
                matches!(self.state, WindowsProgressBarState::Indeterminate),
            ) {
                let progress = progress.clamp(0.0, 1.0);
                taskbar.set_progress_value(hwnd, (progress * 1000.0) as u64, 1000);
            }
            taskbar.set_progress_state(hwnd, taskbar_state);
        }
    }
}

// The taskbar list of the shell, initialized for use
fn taskbar_list() -> Option<ComPtr<ITaskbarList3>> {
    let taskbar = unsafe {
        ComPtr::create(|out: *mut *mut ITaskbarList3| {
            CoCreateInstance(
                &CLSID_TASKBAR_LIST,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_TASKBAR_LIST3,
                out.cast(),
            )
        })
    }
    .ok()?;
    unsafe { taskbar.init() }.is_ok().then_some(taskbar)
}
