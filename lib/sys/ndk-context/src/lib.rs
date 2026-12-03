/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [ndk-context](https://crates.io/crates/ndk-context) crate
//!
//! The Android runtime glue (bwindow's NativeActivity) registers the Java VM and the activity
//! once, every other crate reads them with [`android_context`] instead of passing pointers.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};

static JAVA_VM: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static CONTEXT: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

/// The pointers required to interface with the JNI on Android.
#[derive(Clone, Copy, Debug)]
pub struct AndroidContext {
    java_vm: *mut c_void,
    context_jobject: *mut c_void,
}

impl AndroidContext {
    /// A handle to the `JavaVM` object.
    #[must_use]
    pub const fn vm(self) -> *mut c_void {
        self.java_vm
    }

    /// A global reference to an `android.content.Context`, usually the `Activity`.
    #[must_use]
    pub const fn context(self) -> *mut c_void {
        self.context_jobject
    }
}

/// The registered [`AndroidContext`].
///
/// # Panics
/// When [`initialize_android_context`] was not called.
#[must_use]
pub fn android_context() -> AndroidContext {
    let java_vm = JAVA_VM.load(Ordering::Acquire);
    assert!(!java_vm.is_null(), "android context was not initialized");
    AndroidContext {
        java_vm,
        context_jobject: CONTEXT.load(Ordering::Acquire),
    }
}

/// Register the [`AndroidContext`].
///
/// # Safety
/// The pointers must be the process's Java VM and a global reference to a Context that stays
/// valid until [`release_android_context`]. It must be called once before other crates use it.
///
/// # Panics
/// When the context was already initialized.
pub unsafe fn initialize_android_context(java_vm: *mut c_void, context_jobject: *mut c_void) {
    let registered =
        JAVA_VM.compare_exchange(null_mut(), java_vm, Ordering::AcqRel, Ordering::Acquire);
    assert!(
        registered.is_ok(),
        "android context was already initialized"
    );
    CONTEXT.store(context_jobject, Ordering::Release);
}

/// Remove the [`AndroidContext`] when the activity is destroyed.
///
/// # Safety
/// Must only be called after [`initialize_android_context`], when the context is no longer
/// valid.
///
/// # Panics
/// When the context was not initialized.
pub unsafe fn release_android_context() {
    let previous = JAVA_VM.swap(null_mut(), Ordering::AcqRel);
    assert!(!previous.is_null(), "android context was not initialized");
    CONTEXT.store(null_mut(), Ordering::Release);
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_and_release() {
        let vm = 0x10 as *mut c_void;
        let context = 0x20 as *mut c_void;
        // SAFETY: the dummy pointers are only stored and compared, never dereferenced.
        unsafe { initialize_android_context(vm, context) };
        let ctx = android_context();
        assert_eq!((ctx.vm(), ctx.context()), (vm, context));
        assert!(
            // SAFETY: see above, a second initialization panics before storing anything.
            std::panic::catch_unwind(|| unsafe { initialize_android_context(vm, context) })
                .is_err()
        );
        // SAFETY: see above.
        unsafe { release_android_context() };
        assert!(std::panic::catch_unwind(android_context).is_err());
    }
}
