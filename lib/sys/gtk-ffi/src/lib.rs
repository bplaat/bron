/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]
#![no_std]
#![allow(unsafe_code)]

use core::ffi::{c_char, c_void};

use glib_ffi::{g_type_check_instance_is_a, g_type_from_name};

/// A rectangle in GDK coordinates, also a GtkAllocation.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GdkRectangle {
    /// The left edge.
    pub x: i32,
    /// The top edge.
    pub y: i32,
    /// The width.
    pub width: i32,
    /// The height.
    pub height: i32,
}

/// The event type of a mouse button press.
pub const GDK_BUTTON_PRESS: i32 = 4;
/// Receives pointer motion events.
pub const GDK_POINTER_MOTION_MASK: i32 = 1 << 2;
/// Receives pointer motion events while the first button is held.
pub const GDK_BUTTON1_MOTION_MASK: i32 = 1 << 5;
/// Receives button press events.
pub const GDK_BUTTON_PRESS_MASK: i32 = 1 << 8;
/// Receives button release events.
pub const GDK_BUTTON_RELEASE_MASK: i32 = 1 << 9;
/// Receives key press events.
pub const GDK_KEY_PRESS_MASK: i32 = 1 << 10;
/// Receives pointer leave events.
pub const GDK_LEAVE_NOTIFY_MASK: i32 = 1 << 13;
/// Receives scroll events.
pub const GDK_SCROLL_MASK: i32 = 1 << 21;
/// Receives touchpad gesture events.
pub const GDK_TOUCHPAD_GESTURE_MASK: i32 = 1 << 24;
/// Receives smooth scroll events.
pub const GDK_SMOOTH_SCROLL_MASK: i32 = 1 << 23;
/// The Home key.
pub const GDK_KEY_HOME: u32 = 0xff50;
/// The Up arrow key.
pub const GDK_KEY_UP: u32 = 0xff52;
/// The Down arrow key.
pub const GDK_KEY_DOWN: u32 = 0xff54;
/// The Page Up key.
pub const GDK_KEY_PAGE_UP: u32 = 0xff55;
/// The Page Down key.
pub const GDK_KEY_PAGE_DOWN: u32 = 0xff56;
/// The End key.
pub const GDK_KEY_END: u32 = 0xff57;
/// Shows a scroll bar only when the content does not fit.
pub const GTK_POLICY_AUTOMATIC: i32 = 1;
/// Never shows a scroll bar.
pub const GTK_POLICY_NEVER: i32 = 2;

// MARK: GDK
unsafe extern "C" {
    /// Creates a cursor from its CSS name, or returns null without one.
    pub fn gdk_cursor_new_from_name(display: *mut c_void, name: *const c_char) -> *mut c_void;
    /// The default display.
    pub fn gdk_display_get_default() -> *mut c_void;
    /// Gets the button of a button event, returns whether it has one.
    pub fn gdk_event_get_button(event: *const c_void, button: *mut u32) -> i32;
    /// Gets the position of an event in its window, returns whether it has one.
    pub fn gdk_event_get_coords(event: *const c_void, x: *mut f64, y: *mut f64) -> i32;
    /// The type of an event.
    pub fn gdk_event_get_event_type(event: *const c_void) -> i32;
    /// Gets the key value of a key event, returns whether it has one.
    pub fn gdk_event_get_keyval(event: *const c_void, keyval: *mut u32) -> i32;
    /// Gets the position of an event on the screen, returns whether it has one.
    pub fn gdk_event_get_root_coords(event: *const c_void, x: *mut f64, y: *mut f64) -> i32;
    /// Gets the deltas of a smooth scroll event, returns whether it has them.
    pub fn gdk_event_get_scroll_deltas(event: *const c_void, x: *mut f64, y: *mut f64) -> i32;
    /// Gets the direction of a scroll event, returns whether it has one.
    pub fn gdk_event_get_scroll_direction(event: *const c_void, direction: *mut i32) -> i32;
    /// Gets the modifier state of an event, returns whether it has one.
    pub fn gdk_event_get_state(event: *const c_void, state: *mut u32) -> i32;
    /// The display of a GDK window.
    pub fn gdk_window_get_display(window: *mut c_void) -> *mut c_void;
    /// The state flags of a GDK window, like maximized or fullscreen.
    pub fn gdk_window_get_state(window: *mut c_void) -> u32;
    /// Shows a cursor over a GDK window, the default one for null.
    pub fn gdk_window_set_cursor(window: *mut c_void, cursor: *mut c_void);
}

/// Whether a display is a Wayland display, which GDK only has as a type check macro.
///
/// # Safety
///
/// The display must be a live GdkDisplay on its UI thread.
pub unsafe fn gdk_display_is_wayland(display: *mut c_void) -> bool {
    // SAFETY: The name is NUL-terminated and the caller supplies a live display.
    unsafe {
        let type_ = g_type_from_name(c"GdkWaylandDisplay".as_ptr());
        type_ != 0 && g_type_check_instance_is_a(display, type_) != 0
    }
}

// MARK: GTK
unsafe extern "C" {
    /// The value of an adjustment.
    pub fn gtk_adjustment_get_value(adjustment: *mut c_void) -> f64;
    /// The child of a bin.
    pub fn gtk_bin_get_child(bin: *mut c_void) -> *mut c_void;
    /// Adds a widget to a container.
    pub fn gtk_container_add(container: *mut c_void, widget: *mut c_void);
    /// Lays out the children of a container again.
    pub fn gtk_container_check_resize(container: *mut c_void);
    /// Creates a drawing area.
    pub fn gtk_drawing_area_new() -> *mut c_void;
    /// The text of an entry, owned by the entry.
    pub fn gtk_entry_get_text(entry: *mut c_void) -> *const c_char;
    /// Suggests a file name in a save dialog.
    pub fn gtk_file_chooser_set_current_name(chooser: *mut c_void, name: *const c_char);
    /// Asks before a save dialog overwrites a file.
    pub fn gtk_file_chooser_set_do_overwrite_confirmation(chooser: *mut c_void, confirm: i32);
    /// Creates a scrolled window with its own adjustments for null ones.
    pub fn gtk_scrolled_window_new(
        hadjustment: *mut c_void,
        vadjustment: *mut c_void,
    ) -> *mut c_void;
    /// The vertical adjustment of a scrolled window.
    pub fn gtk_scrolled_window_get_vadjustment(window: *mut c_void) -> *mut c_void;
    /// Sets when a scrolled window shows its scroll bars.
    pub fn gtk_scrolled_window_set_policy(window: *mut c_void, horizontal: i32, vertical: i32);
    /// Receives more events in a widget.
    pub fn gtk_widget_add_events(widget: *mut c_void, events: i32);
    /// Destroys a widget.
    pub fn gtk_widget_destroy(widget: *mut c_void);
    /// The action group of a prefix of a widget or its ancestors.
    pub fn gtk_widget_get_action_group(widget: *mut c_void, prefix: *const c_char) -> *mut c_void;
    /// The allocated height of a widget.
    pub fn gtk_widget_get_allocated_height(widget: *mut c_void) -> i32;
    /// The allocated width of a widget.
    pub fn gtk_widget_get_allocated_width(widget: *mut c_void) -> i32;
    /// Gets the allocation of a widget in its parent window.
    pub fn gtk_widget_get_allocation(widget: *mut c_void, allocation: *mut GdkRectangle);
    /// Whether a widget is mapped.
    pub fn gtk_widget_get_mapped(widget: *mut c_void) -> i32;
    /// The scale factor of a widget.
    pub fn gtk_widget_get_scale_factor(widget: *mut c_void) -> i32;
    /// The GDK window of a realized widget, or null.
    pub fn gtk_widget_get_window(widget: *mut c_void) -> *mut c_void;
    /// Focuses a widget.
    pub fn gtk_widget_grab_focus(widget: *mut c_void);
    /// Hides a widget.
    pub fn gtk_widget_hide(widget: *mut c_void);
    /// Adds an action group under a prefix to a widget, or removes it for null.
    pub fn gtk_widget_insert_action_group(
        widget: *mut c_void,
        prefix: *const c_char,
        group: *mut c_void,
    );
    /// Draws a widget again.
    pub fn gtk_widget_queue_draw(widget: *mut c_void);
    /// Lets a widget take the keyboard focus.
    pub fn gtk_widget_set_can_focus(widget: *mut c_void, can_focus: i32);
    /// Sets the smallest size of a widget, -1 for its natural size.
    pub fn gtk_widget_set_size_request(widget: *mut c_void, width: i32, height: i32);
    /// Shows a widget.
    pub fn gtk_widget_show(widget: *mut c_void);
    /// Shows a widget and all its children.
    pub fn gtk_widget_show_all(widget: *mut c_void);
    /// Unrealizes a widget.
    pub fn gtk_widget_unrealize(widget: *mut c_void);
    /// Resizes a window.
    pub fn gtk_window_resize(window: *mut c_void, width: i32, height: i32);
    /// Sets the size a window opens with.
    pub fn gtk_window_set_default_size(window: *mut c_void, width: i32, height: i32);
}

// MARK: GIO
unsafe extern "C" {
    /// The name of an action, owned by the action.
    pub fn g_action_get_name(action: *mut c_void) -> *const c_char;
    /// Adds an action to an action map, replacing one of the same name.
    pub fn g_action_map_add_action(map: *mut c_void, action: *mut c_void);
    /// The action of a name in an action map, or null.
    pub fn g_action_map_lookup_action(map: *mut c_void, name: *const c_char) -> *mut c_void;
    /// Creates an empty action group.
    pub fn g_simple_action_group_new() -> *mut c_void;
    /// Creates an action with a parameter of a type, or without one for null.
    pub fn g_simple_action_new(name: *const c_char, parameter_type: *const c_void) -> *mut c_void;
    /// Enables or disables an action.
    pub fn g_simple_action_set_enabled(action: *mut c_void, enabled: i32);
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use core::mem::size_of;

    use super::*;

    #[test]
    fn matches_the_gdk_rectangle_layout() {
        assert_eq!(size_of::<GdkRectangle>(), 16);
    }
}
