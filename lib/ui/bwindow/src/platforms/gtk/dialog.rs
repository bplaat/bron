/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::null_mut;

use super::c_string;
use super::headers::*;

const FIRST_CUSTOM_RESPONSE: i32 = 1;

pub(crate) struct PlatformMessageDialog;

impl crate::MessageDialogInterface for PlatformMessageDialog {
    fn show(dialog: crate::MessageDialog<'_>) -> crate::MessageDialogResult {
        unsafe {
            let parent = dialog
                .parent
                .map(|window| window.0.window)
                .unwrap_or(null_mut());
            let description = c_string(&dialog.description);
            let message_type = match dialog.level {
                crate::MessageLevel::Info => GTK_MESSAGE_INFO,
                crate::MessageLevel::Warning => GTK_MESSAGE_WARNING,
                crate::MessageLevel::Error => GTK_MESSAGE_ERROR,
            };
            let message = gtk_message_dialog_new(
                parent,
                GTK_DIALOG_MODAL | GTK_DIALOG_DESTROY_WITH_PARENT,
                message_type,
                GTK_BUTTONS_NONE,
                c"%s".as_ptr(),
                description.as_ptr(),
            );
            if !dialog.title.is_empty() {
                let title = c_string(&dialog.title);
                gtk_window_set_title(message as *mut GtkWindow, title.as_ptr());
            }

            let labels = crate::dialog::message_button_labels(&dialog.buttons);
            for (index, label) in labels.iter().enumerate() {
                let label = c_string(label);
                gtk_dialog_add_button(
                    message as *mut GtkDialog,
                    label.as_ptr(),
                    FIRST_CUSTOM_RESPONSE + index as i32,
                );
            }
            gtk_dialog_set_default_response(message as *mut GtkDialog, FIRST_CUSTOM_RESPONSE);

            let response = gtk_dialog_run(message as *mut GtkDialog);
            gtk_widget_destroy(message);
            if response < FIRST_CUSTOM_RESPONSE {
                crate::MessageDialogResult::Cancel
            } else {
                crate::dialog::message_dialog_result(
                    &dialog.buttons,
                    (response - FIRST_CUSTOM_RESPONSE) as usize,
                )
            }
        }
    }
}

pub(crate) struct PlatformFileDialog;

impl crate::FileDialogInterface for PlatformFileDialog {
    fn pick_file(dialog: crate::FileDialog<'_>) -> Option<PathBuf> {
        run_file_dialog(dialog, Action::Open { multiple: false })?
            .into_iter()
            .next()
    }

    fn pick_files(dialog: crate::FileDialog<'_>) -> Option<Vec<PathBuf>> {
        run_file_dialog(dialog, Action::Open { multiple: true })
    }

    fn pick_folder(dialog: crate::FileDialog<'_>) -> Option<PathBuf> {
        run_file_dialog(dialog, Action::SelectFolder)?
            .into_iter()
            .next()
    }

    fn save_file(dialog: crate::FileDialog<'_>) -> Option<PathBuf> {
        run_file_dialog(dialog, Action::Save)?.into_iter().next()
    }
}

#[derive(Clone, Copy)]
enum Action {
    Open { multiple: bool },
    SelectFolder,
    Save,
}

// Runs a file chooser, a native one unless a save dialog takes extra widgets: a native
// chooser can be another process.
fn run_file_dialog(mut dialog: crate::FileDialog<'_>, action: Action) -> Option<Vec<PathBuf>> {
    let (kind, default_title, accept) = match action {
        Action::Open { .. } => (GTK_FILE_CHOOSER_ACTION_OPEN, "Open File", c"_Open"),
        Action::SelectFolder => (
            GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER,
            "Select Folder",
            c"_Select",
        ),
        Action::Save => (GTK_FILE_CHOOSER_ACTION_SAVE, "Save File", c"_Save"),
    };
    let customize = match action {
        Action::Open { .. } | Action::SelectFolder => None,
        Action::Save => dialog.customize.take(),
    };
    let native = cfg!(gtk3_20) && customize.is_none();
    let title = c_string(dialog.title.as_deref().unwrap_or(default_title));
    let parent = dialog
        .parent
        .map(|window| window.0.window)
        .unwrap_or(null_mut());
    unsafe {
        let chooser = if native {
            cfg_select! {
                gtk3_20 => gtk_file_chooser_native_new(
                    title.as_ptr(),
                    parent,
                    kind,
                    accept.as_ptr(),
                    c"_Cancel".as_ptr(),
                ) as *mut c_void,
                _ => unreachable!("native file choosers need GTK 3.20"),
            }
        } else {
            gtk_file_chooser_dialog_new(
                title.as_ptr(),
                parent,
                kind,
                c"_Cancel".as_ptr(),
                GTK_RESPONSE_CANCEL,
                accept.as_ptr(),
                GTK_RESPONSE_ACCEPT,
                std::ptr::null::<c_char>(),
            ) as *mut c_void
        };

        match action {
            Action::Open { multiple } => {
                gtk_file_chooser_set_select_multiple(chooser, GBoolean::from(multiple));
            }
            Action::SelectFolder => {}
            Action::Save => gtk_file_chooser_set_do_overwrite_confirmation(chooser, 1),
        }
        if let Some(dir) = &dialog.directory
            && let Ok(dir) = CString::new(dir.as_os_str().as_bytes())
        {
            gtk_file_chooser_set_current_folder(chooser, dir.as_ptr());
        }
        if let (Action::Save, Some(filename)) = (action, &dialog.filename) {
            gtk_file_chooser_set_current_name(chooser, c_string(filename).as_ptr());
        }
        add_gtk_filters(chooser, &dialog.filters);
        if let Some(customize) = customize {
            customize(crate::NativeFileDialog::Gtk(chooser));
        }

        let result = if native {
            cfg_select! {
                gtk3_20 => gtk_native_dialog_run(chooser as *mut GtkNativeDialog),
                _ => unreachable!("native file choosers need GTK 3.20"),
            }
        } else {
            gtk_dialog_run(chooser as *mut GtkDialog)
        };
        let paths = (result == GTK_RESPONSE_ACCEPT).then(|| {
            let mut paths = Vec::new();
            let list = gtk_file_chooser_get_filenames(chooser);
            let mut node = list;
            while !node.is_null() {
                let raw = (*node).data as *const c_char;
                if !raw.is_null() {
                    paths.push(PathBuf::from(OsStr::from_bytes(
                        CStr::from_ptr(raw).to_bytes(),
                    )));
                }
                node = (*node).next;
            }
            g_slist_free_full(list, g_free);
            paths
        });

        if native {
            g_object_unref(chooser.cast());
        } else {
            gtk_widget_destroy(chooser as *mut GtkWidget);
        }
        paths.filter(|paths| !paths.is_empty())
    }
}

unsafe fn add_gtk_filters(chooser: *mut c_void, filters: &[crate::FileDialogFilter]) {
    for filter in filters {
        unsafe {
            let f = gtk_file_filter_new();
            gtk_file_filter_set_name(f, c_string(&filter.name).as_ptr());
            for ext in &filter.extensions {
                gtk_file_filter_add_pattern(f, c_string(&format!("*.{ext}")).as_ptr());
            }
            gtk_file_chooser_add_filter(chooser, f);
        }
    }
}
