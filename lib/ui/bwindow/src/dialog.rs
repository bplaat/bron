/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::c_void;

use crate::platforms::{PlatformFileDialog, PlatformMessageDialog};

// MARK: Message dialogs
/// Message dialog level
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageLevel {
    /// Informational message
    #[default]
    Info,
    /// Warning message
    Warning,
    /// Error message
    Error,
}

/// Message dialog buttons
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MessageButtons {
    /// OK button
    #[default]
    Ok,
    /// OK and Cancel buttons
    OkCancel,
    /// Yes and No buttons
    YesNo,
    /// Yes, No, and Cancel buttons
    YesNoCancel,
    /// One custom button
    OkCustom(String),
    /// Two custom buttons
    OkCancelCustom(String, String),
    /// Three custom buttons
    YesNoCancelCustom(String, String, String),
}

/// Message dialog result
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MessageDialogResult {
    /// Yes was selected
    Yes,
    /// No was selected
    No,
    /// OK was selected
    #[default]
    Ok,
    /// The dialog was cancelled
    Cancel,
    /// A custom button was selected
    Custom(String),
}

#[cfg(not(windows))]
pub(crate) fn message_button_labels(buttons: &MessageButtons) -> Vec<&str> {
    match buttons {
        MessageButtons::Ok => vec!["OK"],
        MessageButtons::OkCancel => vec!["OK", "Cancel"],
        MessageButtons::YesNo => vec!["Yes", "No"],
        MessageButtons::YesNoCancel => vec!["Yes", "No", "Cancel"],
        MessageButtons::OkCustom(ok) => vec![ok],
        MessageButtons::OkCancelCustom(ok, cancel) => vec![ok, cancel],
        MessageButtons::YesNoCancelCustom(yes, no, cancel) => vec![yes, no, cancel],
    }
}

pub(crate) fn message_dialog_result(buttons: &MessageButtons, index: usize) -> MessageDialogResult {
    match (buttons, index) {
        (MessageButtons::Ok | MessageButtons::OkCancel, 0) => MessageDialogResult::Ok,
        (MessageButtons::YesNo | MessageButtons::YesNoCancel, 0) => MessageDialogResult::Yes,
        (MessageButtons::YesNo, _) | (MessageButtons::YesNoCancel, 1) => MessageDialogResult::No,
        (MessageButtons::OkCustom(ok) | MessageButtons::OkCancelCustom(ok, _), 0) => {
            MessageDialogResult::Custom(ok.clone())
        }
        (MessageButtons::YesNoCancelCustom(yes, _, _), 0) => {
            MessageDialogResult::Custom(yes.clone())
        }
        (MessageButtons::YesNoCancelCustom(_, no, _), 1) => MessageDialogResult::Custom(no.clone()),
        (
            MessageButtons::OkCancelCustom(_, cancel)
            | MessageButtons::YesNoCancelCustom(_, _, cancel),
            _,
        ) => MessageDialogResult::Custom(cancel.clone()),
        _ => MessageDialogResult::Cancel,
    }
}

pub(crate) trait MessageDialogInterface {
    fn show(dialog: MessageDialog<'_>) -> MessageDialogResult;
}

/// Native message dialog builder
#[derive(Default)]
pub struct MessageDialog<'a> {
    pub(crate) parent: Option<&'a crate::platforms::PlatformWindow>,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) level: MessageLevel,
    pub(crate) buttons: MessageButtons,
}

impl<'a> MessageDialog<'a> {
    /// Create a message dialog
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the parent window
    pub const fn parent(mut self, window: &'a crate::Window) -> Self {
        self.parent = Some(&window.platform);
        self
    }

    /// Set the dialog title
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Set the dialog description
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Set the message level
    pub const fn level(mut self, level: MessageLevel) -> Self {
        self.level = level;
        self
    }

    /// Set the dialog buttons
    pub fn buttons(mut self, buttons: MessageButtons) -> Self {
        self.buttons = buttons;
        self
    }

    /// Show the dialog and return the selected button
    pub fn show(self) -> MessageDialogResult {
        PlatformMessageDialog::show(self)
    }
}

// MARK: File dialogs
pub(crate) struct FileDialogFilter {
    #[cfg_attr(
        target_os = "macos",
        allow(dead_code, reason = "AppKit only filters on extensions")
    )]
    pub(crate) name: String,
    pub(crate) extensions: Vec<String>,
}

pub(crate) trait FileDialogInterface {
    fn pick_file(dialog: FileDialog<'_>) -> Option<std::path::PathBuf>;
    fn pick_files(dialog: FileDialog<'_>) -> Option<Vec<std::path::PathBuf>>;
    fn pick_folder(dialog: FileDialog<'_>) -> Option<std::path::PathBuf>;
    fn save_file(dialog: FileDialog<'_>) -> Option<std::path::PathBuf>;
}

/// The native dialog of a save dialog, which [`FileDialog::customize`] adds its controls to.
#[derive(Clone, Copy, Debug)]
pub enum NativeFileDialog {
    /// An AppKit NSSavePanel pointer.
    AppKit(*mut c_void),
    /// A COM IFileSaveDialog pointer.
    Win32(*mut c_void),
    /// A GTK 3 GtkFileChooserDialog pointer, which unlike a native chooser takes extra widgets.
    Gtk(*mut c_void),
}

/// File dialog builder
#[derive(Default)]
pub struct FileDialog<'a> {
    pub(crate) parent: Option<&'a crate::platforms::PlatformWindow>,
    pub(crate) title: Option<String>,
    pub(crate) directory: Option<std::path::PathBuf>,
    pub(crate) filename: Option<String>,
    pub(crate) filters: Vec<FileDialogFilter>,
    pub(crate) customize: Option<Box<dyn FnOnce(NativeFileDialog) + 'a>>,
}

impl<'a> FileDialog<'a> {
    /// Create new file dialog
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the parent window
    pub const fn parent(mut self, window: &'a crate::Window) -> Self {
        self.parent = Some(&window.platform);
        self
    }

    /// Set dialog title
    pub fn title(mut self, title: impl AsRef<str>) -> Self {
        self.title = Some(title.as_ref().to_string());
        self
    }

    /// Set starting directory
    pub fn directory(mut self, path: impl AsRef<std::path::Path>) -> Self {
        self.directory = Some(path.as_ref().to_path_buf());
        self
    }

    /// Set default file name (used for save dialogs)
    pub fn file_name(mut self, filename: impl AsRef<str>) -> Self {
        self.filename = Some(filename.as_ref().to_string());
        self
    }

    /// Add a file filter (name + list of extensions without dot)
    pub fn add_filter(mut self, name: impl AsRef<str>, extensions: &[impl AsRef<str>]) -> Self {
        self.filters.push(FileDialogFilter {
            name: name.as_ref().to_string(),
            extensions: extensions.iter().map(|e| e.as_ref().to_string()).collect(),
        });
        self
    }

    /// Adds platform controls to a save dialog: runs with the native dialog right before it
    /// opens, set up with everything else of this builder. Windows XP file dialogs do not
    /// support this callback; Windows Vista and newer use the COM save dialog.
    pub fn customize(mut self, customize: impl FnOnce(NativeFileDialog) + 'a) -> Self {
        self.customize = Some(Box::new(customize));
        self
    }

    /// Open a single-file picker dialog
    pub fn pick_file(self) -> Option<std::path::PathBuf> {
        PlatformFileDialog::pick_file(self)
    }

    /// Open a multi-file picker dialog
    pub fn pick_files(self) -> Option<Vec<std::path::PathBuf>> {
        PlatformFileDialog::pick_files(self)
    }

    /// Open a single-folder picker dialog, which ignores the file filters
    pub fn pick_folder(mut self) -> Option<std::path::PathBuf> {
        self.filters.clear();
        PlatformFileDialog::pick_folder(self)
    }

    /// Open a save-file dialog
    pub fn save_file(self) -> Option<std::path::PathBuf> {
        PlatformFileDialog::save_file(self)
    }
}
