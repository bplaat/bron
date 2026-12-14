/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! GLib and GObject ownership for hand-written GTK, WebKitGTK and libsecret bindings.
//!
//! Declares object reference counting, floating-reference sinking, GError cleanup and the
//! signal connection ABI and links glib-2.0 and gobject-2.0. Each crate keeps its toolkit
//! declarations in its own headers and links their libraries from its build script.

#![no_std]
#![allow(unsafe_code)]

use core::ffi::{CStr, c_char, c_ulong, c_void};
use core::ptr::NonNull;

/// An opaque GObject instance.
#[repr(C)]
pub struct GObject([u8; 0]);

/// A GLib error domain identifier.
pub type GQuark = u32;

/// An error reported through a GLib out parameter.
#[repr(C)]
pub struct GError {
    /// The error domain.
    pub domain: GQuark,
    /// The domain specific error code.
    pub code: i32,
    /// A NUL-terminated, human readable message.
    pub message: *mut c_char,
}

/// Connects a handler that runs before the default handler.
pub const G_CONNECT_DEFAULT: i32 = 0;
/// Connects a handler that runs after the default handler.
pub const G_CONNECT_AFTER: i32 = 1;
/// Passes the user data as the first handler argument and the instance as the last.
pub const G_CONNECT_SWAPPED: i32 = 2;
/// Matches signal handlers by their user data.
pub const G_SIGNAL_MATCH_DATA: u32 = 1 << 4;

unsafe extern "C" {
    /// Frees memory allocated by GLib.
    pub fn g_free(memory: *mut c_void);
    /// Frees an error and its message.
    pub fn g_error_free(error: *mut GError);
    /// Acquires a reference to an object and returns it.
    pub fn g_object_ref(object: *mut c_void) -> *mut c_void;
    /// Takes ownership of a floating reference, or acquires a reference to a non-floating object.
    pub fn g_object_ref_sink(object: *mut c_void) -> *mut c_void;
    /// Releases a reference to an object.
    pub fn g_object_unref(object: *mut c_void);
    /// Connects a C handler, whose signature must match the signal, and returns its handler ID.
    /// GLib calls destroy_data with data and the closure when the handler is disconnected.
    pub fn g_signal_connect_data(
        instance: *mut c_void,
        detailed_signal: *const c_char,
        c_handler: *const c_void,
        data: *const c_void,
        destroy_data: *const c_void,
        connect_flags: i32,
    ) -> c_ulong;
    /// Disconnects the handlers that match every criterion selected by mask and returns their count.
    pub fn g_signal_handlers_disconnect_matched(
        instance: *mut c_void,
        mask: u32,
        signal_id: u32,
        detail: u32,
        closure: *mut c_void,
        func: *mut c_void,
        data: *mut c_void,
    ) -> u32;
}

/// An owned GError that is freed on drop.
pub struct OwnedError(NonNull<GError>);

impl OwnedError {
    /// Takes ownership of an error if the out parameter received one.
    ///
    /// # Safety
    ///
    /// A non-null pointer must be a GError owned by the caller and not freed elsewhere.
    pub const unsafe fn from_raw(error: *mut GError) -> Option<Self> {
        match NonNull::new(error) {
            Some(error) => Some(Self(error)),
            None => None,
        }
    }

    /// The error message.
    pub const fn message(&self) -> &CStr {
        // SAFETY: An owned GError keeps its NUL-terminated message until it is freed.
        unsafe { CStr::from_ptr(self.0.as_ref().message) }
    }
}

impl Drop for OwnedError {
    fn drop(&mut self) {
        // SAFETY: The error is owned and freed exactly once.
        unsafe { g_error_free(self.0.as_ptr()) };
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use core::mem::{offset_of, size_of};

    use super::*;

    #[test]
    fn matches_the_glib_error_layout() {
        assert_eq!(offset_of!(GError, domain), 0);
        assert_eq!(offset_of!(GError, code), 4);
        assert_eq!(offset_of!(GError, message), 8);
        assert_eq!(size_of::<GError>(), 8 + size_of::<*mut c_char>());
    }
}
