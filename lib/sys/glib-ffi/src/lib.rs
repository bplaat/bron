/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]
#![no_std]
#![allow(unsafe_code)]

use core::ffi::{CStr, c_char, c_int, c_ulong, c_void};
use core::ops::Deref;
use core::ptr::NonNull;

/// An opaque GObject instance.
#[repr(C)]
pub struct GObject([u8; 0]);

/// A GLib error domain identifier.
pub type GQuark = u32;

/// A GLib boolean, a C int that is zero for false.
pub type GBoolean = c_int;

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
    /// The data an object keeps under a key, or null.
    pub fn g_object_get_data(object: *mut c_void, key: *const c_char) -> *mut c_void;
    /// Keeps data in an object under a key, replacing the data it had.
    pub fn g_object_set_data(object: *mut c_void, key: *const c_char, data: *mut c_void);
    /// The type of a registered type name, or zero.
    pub fn g_type_from_name(name: *const c_char) -> usize;
    /// Whether an instance is of a type or one derived from it.
    pub fn g_type_check_instance_is_a(instance: *mut c_void, type_: usize) -> GBoolean;
    /// Removes the main loop source of an ID, returns whether it found one.
    pub fn g_source_remove(tag: u32) -> GBoolean;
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

/// An owned NUL-terminated GLib string that is freed on drop.
pub struct OwnedString(NonNull<c_char>);

impl OwnedString {
    /// Takes ownership of a string if the pointer is non-null.
    ///
    /// # Safety
    ///
    /// A non-null pointer must be a NUL-terminated string allocated by GLib, owned by the
    /// caller and not freed elsewhere.
    pub const unsafe fn from_raw(string: *mut c_char) -> Option<Self> {
        match NonNull::new(string) {
            Some(string) => Some(Self(string)),
            None => None,
        }
    }
}

impl Deref for OwnedString {
    type Target = CStr;

    fn deref(&self) -> &CStr {
        // SAFETY: An owned string stays NUL-terminated until it is freed.
        unsafe { CStr::from_ptr(self.0.as_ptr()) }
    }
}

impl Drop for OwnedString {
    fn drop(&mut self) {
        // SAFETY: The string is owned and freed exactly once.
        unsafe { g_free(self.0.as_ptr().cast()) };
    }
}

/// An owned GObject reference that is released on drop.
pub struct OwnedObject<T>(NonNull<T>);

impl<T> OwnedObject<T> {
    /// Takes ownership of a full reference if the pointer is non-null.
    ///
    /// # Safety
    ///
    /// A non-null pointer must be a GObject carrying a reference owned by the caller.
    pub const unsafe fn from_raw(object: *mut T) -> Option<Self> {
        match NonNull::new(object) {
            Some(object) => Some(Self(object)),
            None => None,
        }
    }

    /// Acquires a reference if the pointer is non-null.
    ///
    /// # Safety
    ///
    /// A non-null pointer must be a live GObject.
    pub unsafe fn retain(object: *mut T) -> Option<Self> {
        if object.is_null() {
            return None;
        }
        // SAFETY: The caller supplies a live GObject, returned with a new reference.
        unsafe { Self::from_raw(g_object_ref(object.cast()).cast()) }
    }

    /// Takes ownership of a floating reference, or acquires one to a non-floating object,
    /// if the pointer is non-null.
    ///
    /// # Safety
    ///
    /// A non-null pointer must be a live GObject.
    pub unsafe fn from_floating(object: *mut T) -> Option<Self> {
        if object.is_null() {
            return None;
        }
        // SAFETY: The caller supplies a live GObject, returned with a full reference.
        unsafe { Self::from_raw(g_object_ref_sink(object.cast()).cast()) }
    }

    /// Borrows the object pointer.
    pub const fn as_ptr(&self) -> *mut T {
        self.0.as_ptr()
    }
}

impl<T> Clone for OwnedObject<T> {
    fn clone(&self) -> Self {
        // SAFETY: The owned reference keeps the object live while another is acquired.
        unsafe { g_object_ref(self.as_ptr().cast()) };
        Self(self.0)
    }
}

impl<T> Drop for OwnedObject<T> {
    fn drop(&mut self) {
        // SAFETY: The reference is owned and released exactly once.
        unsafe { g_object_unref(self.as_ptr().cast()) };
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

    // The build script links GLib on the GTK platforms only.
    #[cfg(not(any(
        target_vendor = "apple",
        target_os = "windows",
        target_os = "android",
        target_family = "wasm"
    )))]
    mod objects {
        use core::cell::Cell;
        use core::ptr::{null, null_mut};

        use super::*;

        unsafe extern "C" {
            fn g_object_get_type() -> usize;
            fn g_initially_unowned_get_type() -> usize;
            fn g_object_new(
                object_type: usize,
                first_property_name: *const c_char,
                ...
            ) -> *mut c_void;
            fn g_object_is_floating(object: *mut c_void) -> i32;
            fn g_strdup(string: *const c_char) -> *mut c_char;
            fn g_object_weak_ref(
                object: *mut c_void,
                notify: extern "C" fn(*mut c_void, *mut c_void),
                data: *mut c_void,
            );
        }

        extern "C" fn finalized(data: *mut c_void, _: *mut c_void) {
            // SAFETY: The data is the flag of the test, which outlives the object.
            unsafe { (*data.cast::<Cell<bool>>()).set(true) };
        }

        // A new object of a type, which sets the flag when it is finalized.
        unsafe fn watched(object_type: usize, flag: &Cell<bool>) -> *mut c_void {
            // SAFETY: The type is instantiable and the flag outlives the object.
            unsafe {
                let object = g_object_new(object_type, null::<c_char>());
                g_object_weak_ref(
                    object,
                    finalized,
                    core::ptr::from_ref(flag).cast_mut().cast(),
                );
                object
            }
        }

        #[test]
        fn releases_owned_references() {
            let flag = Cell::new(false);
            // SAFETY: A new GObject carries a full reference.
            let object = unsafe { OwnedObject::from_raw(watched(g_object_get_type(), &flag)) }
                .expect("object");
            // SAFETY: The object is alive.
            let retained = unsafe { OwnedObject::retain(object.as_ptr()) }.expect("retained");
            let cloned = object.clone();
            drop(object);
            drop(retained);
            assert!(!flag.get());
            drop(cloned);
            assert!(flag.get());
        }

        #[test]
        fn frees_owned_strings() {
            // SAFETY: A null pointer is no string.
            assert!(unsafe { OwnedString::from_raw(null_mut()) }.is_none());
            // SAFETY: A duplicated string is allocated by GLib and owned by the caller.
            let string =
                unsafe { OwnedString::from_raw(g_strdup(c"glib".as_ptr())) }.expect("string");
            assert_eq!(&*string, c"glib");
        }

        #[test]
        fn sinks_floating_references() {
            let flag = Cell::new(false);
            // SAFETY: A new initially unowned object carries a floating reference.
            let object = unsafe {
                let object = watched(g_initially_unowned_get_type(), &flag);
                assert_ne!(g_object_is_floating(object), 0);
                OwnedObject::from_floating(object).expect("object")
            };
            // SAFETY: The sunk object is alive.
            assert_eq!(unsafe { g_object_is_floating(object.as_ptr()) }, 0);
            drop(object);
            assert!(flag.get());
        }
    }
}
