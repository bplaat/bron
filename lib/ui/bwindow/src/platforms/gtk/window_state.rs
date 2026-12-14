/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::{env, fs};

use super::event_loop::{PlatformMonitor, with_app_id};
use super::headers::*;

/// Restores the position, size and maximized state saved by [`save_window_state`], returns
/// the restored geometry.
pub(super) fn load_window_state(window: *mut GtkWindow) -> Option<GdkRectangle> {
    let file = settings_file()?;
    unsafe {
        let settings = g_key_file_new();
        let mut err = null_mut();
        g_key_file_load_from_file(settings, file.as_ptr(), 0, &mut err);
        let restored = if err.is_null() {
            let group = c"window".as_ptr();
            let get = |key: &std::ffi::CStr| {
                g_key_file_get_integer(settings, group, key.as_ptr(), null_mut())
            };
            let rect = GdkRectangle {
                x: get(c"x"),
                y: get(c"y"),
                width: get(c"width"),
                height: get(c"height"),
            };
            // A window of a disconnected monitor is placed again.
            if PlatformMonitor::all()
                .iter()
                .any(|monitor| intersects(&monitor.rect(), &rect))
            {
                gtk_window_move(window, rect.x, rect.y);
            }
            if rect.width > 0 && rect.height > 0 {
                gtk_window_set_default_size(window, rect.width, rect.height);
            }
            if g_key_file_get_boolean(settings, group, c"maximized".as_ptr(), null_mut()) != 0 {
                gtk_window_maximize(window);
            }
            Some(rect)
        } else {
            g_error_free(err);
            None
        };
        g_key_file_free(settings);
        restored
    }
}

/// The position and size of `window` when it is not maximized or fullscreen.
pub(super) fn restored_geometry(window: *mut GtkWindow) -> Option<GdkRectangle> {
    unsafe {
        let native = gtk_widget_get_window(window.cast());
        if native.is_null()
            || gtk_window_is_maximized(window) != 0
            || gdk_window_get_state(native) & GDK_WINDOW_STATE_FULLSCREEN != 0
        {
            return None;
        }
        let mut rect = GdkRectangle::default();
        gtk_window_get_position(window, &mut rect.x, &mut rect.y);
        gtk_window_get_size(window, &mut rect.width, &mut rect.height);
        Some(rect)
    }
}

/// Writes the restored geometry and maximized state of the window to the config directory
pub(super) fn save_window_state(window: *mut GtkWindow, restored: Option<GdkRectangle>) {
    let Some(file) = settings_file() else {
        return;
    };
    let Some(rect) = restored.or_else(|| restored_geometry(window)) else {
        return;
    };
    unsafe {
        let settings = g_key_file_new();
        let group = c"window".as_ptr();
        g_key_file_set_integer(settings, group, c"x".as_ptr(), rect.x);
        g_key_file_set_integer(settings, group, c"y".as_ptr(), rect.y);
        g_key_file_set_integer(settings, group, c"width".as_ptr(), rect.width);
        g_key_file_set_integer(settings, group, c"height".as_ptr(), rect.height);
        let maximized = gtk_window_is_maximized(window);
        g_key_file_set_boolean(settings, group, c"maximized".as_ptr(), maximized);
        g_key_file_save_to_file(settings, file.as_ptr(), null_mut());
        g_key_file_free(settings);
    }
}

const fn intersects(a: &GdkRectangle, b: &GdkRectangle) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

// The settings file in the config directory, which is created when needed.
fn settings_file() -> Option<CString> {
    let project_dirs = with_app_id(|app_id| match app_id {
        Some(app_id) => directories::ProjectDirs::from(
            &app_id.qualifier,
            &app_id.organization,
            &app_id.application,
        ),
        None => directories::ProjectDirs::from_path(PathBuf::from(
            env::current_exe().ok()?.file_name()?,
        )),
    })?;
    let dir = project_dirs.config_dir();
    fs::create_dir_all(&dir).ok()?;
    CString::new(dir.join("settings.ini").as_os_str().as_bytes()).ok()
}
