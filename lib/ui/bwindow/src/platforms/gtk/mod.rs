/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

pub(crate) use crate::platforms::gtk::content::release_pointer_lock;
#[cfg(feature = "dialog")]
pub(crate) use crate::platforms::gtk::dialog::{PlatformFileDialog, PlatformMessageDialog};
pub(crate) use crate::platforms::gtk::event_loop::{
    PlatformEventLoop, PlatformEventLoopProxy, PlatformMonitor, open_url,
};
pub(crate) use crate::platforms::gtk::frame::FrameSource;
#[cfg(feature = "menu")]
pub(crate) use crate::platforms::gtk::menu::set_action_enabled;
pub(crate) use crate::platforms::gtk::window::{PlatformWindow, embed_native_view};

/// Text ends at its first NUL like on the other platforms, it can come from web pages.
pub(super) fn c_string(text: &str) -> std::ffi::CString {
    let text = text.split('\0').next().unwrap_or_default();
    std::ffi::CString::new(text).expect("text without NUL")
}

mod content;
#[cfg(feature = "dialog")]
mod dialog;
mod event_loop;
#[cfg(feature = "file_drop")]
pub(crate) mod file_drop;
mod frame;
pub(crate) mod headers;
pub(crate) mod input;
mod menu;
mod pointer_lock;
#[cfg(feature = "progress_bar")]
mod progress_bar;
mod theme;
mod window;
#[cfg(feature = "remember_window_state")]
mod window_state;
