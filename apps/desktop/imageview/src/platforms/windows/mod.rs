/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Windows media views: the [WinUI view](winui), and on the `winxp` and `win7` targets, which
//! run on every Windows version from Windows XP, the [classic view](win32) of Win32 common
//! controls where the Windows App Runtime does not load. Both share the Win32 and COM
//! declarations, the panel state, the clipboard and the controls of the Save As dialog.

#![allow(unsafe_code)]

#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
use std::cell::Cell;
use std::cell::RefCell;

use bwindow::EventLoopProxy;
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
use bwindow::{Theme, Window, WindowId};
#[cfg(all(feature = "edit", any(target_vendor = "winxp", target_vendor = "win7")))]
use imageview_core::edit::{Control, Selection, Shape, Tool};
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
use imageview_core::{InfoSection, Media};
#[cfg(feature = "edit")]
use windows_strings::w;

#[cfg(feature = "edit")]
use self::headers::*;
use self::panel::{Panel, PanelState};
pub(crate) use self::recent::note_recent_file;
#[cfg(feature = "edit")]
pub(crate) use self::save::SaveOptions;
pub(crate) use self::winui::MIN_SIZE;
#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
pub(crate) use self::winui::MediaView;
use crate::AppEvent;

mod headers;
mod icon;
mod panel;
mod recent;
#[cfg(feature = "edit")]
mod save;
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
mod win32;
mod winrt;
mod winui;

thread_local! {
    static PROXY: RefCell<Option<EventLoopProxy<AppEvent>>> = const { RefCell::new(None) };
}

#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
thread_local! {
    // Whether the windows show the classic view, because WinUI could not load.
    static CLASSIC: Cell<bool> = const { Cell::new(false) };
}

/// Keeps the proxy the controls send their actions with, and loads WinUI or explains why it
/// can not and exits.
#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
pub(crate) fn init(proxy: EventLoopProxy<AppEvent>) {
    PROXY.with(|stored| *stored.borrow_mut() = Some(proxy));
    winui::init();
}

/// Keeps the proxy the controls send their actions with, and loads WinUI or prepares the
/// common controls of the classic view without it.
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
pub(crate) fn init(proxy: EventLoopProxy<AppEvent>) {
    PROXY.with(|stored| *stored.borrow_mut() = Some(proxy));
    if !winui::init() {
        CLASSIC.set(true);
        win32::init();
    }
}

/// The room the view takes around the media in a window, in logical pixels.
#[cfg_attr(
    not(any(target_vendor = "winxp", target_vendor = "win7")),
    expect(
        clippy::missing_const_for_fn,
        reason = "the older targets check for WinUI at runtime"
    )
)]
pub(crate) fn content_chrome() -> (f32, f32) {
    #[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
    if CLASSIC.get() {
        return win32::content_chrome();
    }
    (0.0, winui::CONTENT_HEADER_HEIGHT)
}

pub(crate) fn shutdown() {
    PROXY.with_borrow_mut(|proxy| *proxy = None);
    #[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
    if CLASSIC.get() {
        return;
    }
    winui::shutdown();
}

// Sends an event to the application.
fn send(event: AppEvent) {
    PROXY.with(|proxy| {
        if let Some(proxy) = proxy.borrow().as_ref() {
            _ = proxy.send_user_event(event);
        }
    });
}

// Puts a PNG image on the clipboard for a window, in the format of that name.
#[cfg(feature = "edit")]
fn copy_png(window: HWND, png: &[u8]) {
    let format = w!("PNG");
    // SAFETY: The clipboard takes over the global memory once it has it, which is freed here
    // otherwise.
    unsafe {
        if OpenClipboard(window) == 0 {
            return;
        }
        EmptyClipboard();
        let memory = GlobalAlloc(GMEM_MOVEABLE, png.len());
        let target = GlobalLock(memory);
        if !target.is_null() {
            std::ptr::copy_nonoverlapping(png.as_ptr(), target.cast(), png.len());
            GlobalUnlock(memory);
            if SetClipboardData(RegisterClipboardFormatW(format.as_ptr()), memory).is_null() {
                GlobalFree(memory);
            }
        } else if !memory.is_null() {
            GlobalFree(memory);
        }
        CloseClipboard();
    }
}

/// The WinUI view, or the classic view where WinUI did not load.
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
pub(crate) enum MediaView {
    WinUi(winui::MediaView),
    Win32(win32::MediaView),
}

// Calls a method of whichever view this is.
#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
macro_rules! forward {
    ($self:ident.$name:ident($($arg:expr),*)) => {
        match $self {
            Self::WinUi(view) => view.$name($($arg),*),
            Self::Win32(view) => view.$name($($arg),*),
        }
    };
}

#[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
impl MediaView {
    /// Fills the window with the media, zoomed to fit.
    pub(crate) fn new(window: &Window, media: Option<Media>, theme: Theme) -> Self {
        if CLASSIC.get() {
            Self::Win32(win32::MediaView::new(window, media))
        } else {
            Self::WinUi(winui::MediaView::new(window, media, theme))
        }
    }

    pub(crate) fn set_media(&mut self, media: Media, zoom_to_fit: bool) {
        forward!(self.set_media(media, zoom_to_fit));
    }

    pub(crate) fn media(&self) -> Media {
        forward!(self.media())
    }

    pub(crate) fn show_alert(&mut self, id: WindowId, title: &str, description: &str, save: bool) {
        forward!(self.show_alert(id, title, description, save));
    }

    pub(crate) fn close_alert(&mut self) {
        forward!(self.close_alert());
    }

    pub(crate) fn zoom_by(&self, factor: f64) {
        forward!(self.zoom_by(factor));
    }

    pub(crate) fn actual_size(&self) {
        forward!(self.actual_size());
    }

    pub(crate) fn zoom_to_fit(&self) {
        forward!(self.zoom_to_fit());
    }

    pub(crate) fn theme_changed(&self, theme: Theme) {
        forward!(self.theme_changed(theme));
    }

    pub(crate) fn set_pages(&self, pages: &[Media], page: usize) {
        forward!(self.set_pages(pages, page));
    }

    pub(crate) fn select_page(&self, page: usize) {
        forward!(self.select_page(page));
    }

    pub(crate) fn toggle_sidebar(&self) {
        forward!(self.toggle_sidebar());
    }

    pub(crate) fn toggle_info(&self) {
        forward!(self.toggle_info());
    }

    pub(crate) fn set_info(&self, sections: &[InfoSection]) {
        forward!(self.set_info(sections));
    }
}

#[cfg(all(feature = "edit", any(target_vendor = "winxp", target_vendor = "win7")))]
impl MediaView {
    pub(crate) fn set_editing(&mut self, editing: bool) {
        forward!(self.set_editing(editing));
    }

    pub(crate) fn show_tool(
        &mut self,
        window: WindowId,
        tool: Tool,
        controls: &[Control],
        values: &[f32],
        defaults: &[f32],
        action: &str,
    ) {
        forward!(self.show_tool(window, tool, controls, values, defaults, action));
    }

    pub(crate) fn set_tool_values(&self, values: &[f32]) {
        forward!(self.set_tool_values(values));
    }

    pub(crate) fn close_tool(&mut self) {
        forward!(self.close_tool());
    }

    pub(crate) fn set_selecting(&self, shape: Option<Shape>) {
        forward!(self.set_selecting(shape));
    }

    pub(crate) fn selection(&self) -> Option<Selection> {
        forward!(self.selection())
    }

    pub(crate) fn invert_selection(&self) {
        forward!(self.invert_selection());
    }

    pub(crate) fn copy_png(&self, png: &[u8]) {
        forward!(self.copy_png(png));
    }

    pub(crate) fn set_preview(&self, preview: Option<Media>) {
        forward!(self.set_preview(preview));
    }

    pub(crate) fn set_crop_rect(&self, rect: (u32, u32, u32, u32)) {
        forward!(self.set_crop_rect(rect));
    }

    pub(crate) fn set_crop_aspect(&self, aspect: Option<f64>) {
        forward!(self.set_crop_aspect(aspect));
    }

    pub(crate) fn crop_rect(&self) -> (u32, u32, u32, u32) {
        forward!(self.crop_rect())
    }

    pub(crate) fn longest_pixels(&self) -> u32 {
        forward!(self.longest_pixels())
    }

    pub(crate) fn set_busy(&self, busy: bool) {
        forward!(self.set_busy(busy));
    }
}
