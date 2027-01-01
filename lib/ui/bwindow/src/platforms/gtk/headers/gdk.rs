/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs)]
#![allow(unused)]

use std::ffi::{c_char, c_void};

pub(crate) use gtk_ffi::GdkRectangle;

use super::glib::GBoolean;

// MARK: GDK
pub(crate) const GDK_WINDOW_STATE_FULLSCREEN: u32 = 1 << 4;
// Untyped like in gtk-ffi, which has the functions these share.
pub(crate) type GdkDisplay = c_void;
#[repr(C)]
pub(crate) struct GdkDragContext([u8; 0]);
pub(crate) type GdkEvent = c_void;
#[repr(C)]
pub(crate) struct GdkRGBA {
    pub(crate) red: f64,
    pub(crate) green: f64,
    pub(crate) blue: f64,
    pub(crate) alpha: f64,
}
// GTK < 3.22
#[repr(C)]
pub(crate) struct GdkScreen([u8; 0]);

// GTK 3.22+
#[repr(C)]
pub(crate) struct GdkMonitor([u8; 0]);

#[repr(C)]
pub(crate) struct GdkKeymap([u8; 0]);
#[repr(C)]
pub(crate) struct GdkKeymapKey {
    pub(crate) keycode: u32,
    pub(crate) group: i32,
    pub(crate) level: i32,
}
unsafe extern "C" {
    pub(crate) fn gdk_keymap_get_for_display(display: *mut GdkDisplay) -> *mut GdkKeymap;
    pub(crate) fn gdk_keymap_get_entries_for_keyval(
        keymap: *mut GdkKeymap,
        keyval: u32,
        keys: *mut *mut GdkKeymapKey,
        count: *mut i32,
    ) -> i32;
    pub(crate) fn gdk_keymap_translate_keyboard_state(
        keymap: *mut GdkKeymap,
        keycode: u32,
        state: u32,
        group: i32,
        keyval: *mut u32,
        effective_group: *mut i32,
        level: *mut i32,
        consumed: *mut u32,
    ) -> i32;
    pub(crate) fn gdk_event_get_keycode(event: *const GdkEvent, code: *mut u16) -> i32;
    pub(crate) fn gdk_keyval_to_unicode(keyval: u32) -> u32;

    // GTK < 3.22
    pub(crate) fn gdk_screen_get_default() -> *mut GdkScreen;
    pub(crate) fn gdk_screen_get_n_monitors(screen: *mut GdkScreen) -> i32;
    pub(crate) fn gdk_screen_get_primary_monitor(screen: *mut GdkScreen) -> i32;
    pub(crate) fn gdk_screen_get_monitor_geometry(
        screen: *mut GdkScreen,
        monitor_num: i32,
        dest: *mut GdkRectangle,
    );
    pub(crate) fn gdk_screen_get_monitor_workarea(
        screen: *mut GdkScreen,
        monitor_num: i32,
        dest: *mut GdkRectangle,
    );
    pub(crate) fn gdk_screen_get_monitor_scale_factor(
        screen: *mut GdkScreen,
        monitor_num: i32,
    ) -> i32;
    pub(crate) fn gdk_screen_get_monitor_plug_name(
        screen: *mut GdkScreen,
        monitor_num: i32,
    ) -> *mut c_char;

    // GTK 3.22+
    pub(crate) fn gdk_display_get_n_monitors(display: *mut GdkDisplay) -> i32;
    pub(crate) fn gdk_display_get_monitor(
        display: *mut GdkDisplay,
        monitor_num: i32,
    ) -> *mut GdkMonitor;
    pub(crate) fn gdk_display_get_primary_monitor(display: *mut GdkDisplay) -> *mut GdkMonitor;
    pub(crate) fn gdk_monitor_get_model(monitor: *mut GdkMonitor) -> *const c_char;
    pub(crate) fn gdk_monitor_get_geometry(monitor: *mut GdkMonitor, geometry: *mut GdkRectangle);
    pub(crate) fn gdk_monitor_get_workarea(monitor: *mut GdkMonitor, workarea: *mut GdkRectangle);
    pub(crate) fn gdk_monitor_get_scale_factor(monitor: *mut GdkMonitor) -> i32;
    pub(crate) fn gdk_monitor_is_primary(monitor: *mut GdkMonitor) -> GBoolean;
}
