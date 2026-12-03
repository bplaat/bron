/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [ndk-context](https://crates.io/crates/ndk-context) crate
//!
//! The Android host registers the Java VM and a Context during startup. The JNI helpers
//! use that registration to attach the current thread and manage local references.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::Mutex;

#[cfg(target_os = "android")]
use jni::objects::JObject;
#[cfg(target_os = "android")]
use jni::vm::JavaVM;
#[cfg(target_os = "android")]
use jni::{Env, errors};

static CONTEXT: Mutex<Option<AndroidContext>> = Mutex::new(None);

/// The pointers required to interface with the JNI on Android.
#[derive(Clone, Copy, Debug)]
pub struct AndroidContext {
    java_vm: *mut c_void,
    context_jobject: *mut c_void,
}

// SAFETY: the VM and the global JNI reference can be used from any attached thread.
unsafe impl Send for AndroidContext {}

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

    #[cfg(target_os = "android")]
    fn java_vm(self) -> JavaVM {
        // SAFETY: initialization requires the valid Java VM of this process.
        unsafe { JavaVM::from_raw(self.vm().cast()) }
    }
}

/// The registered [`AndroidContext`].
///
/// # Panics
/// When [`initialize_android_context`] was not called.
#[must_use]
pub fn android_context() -> AndroidContext {
    try_android_context().expect("android context was not initialized")
}

/// The registered context, if initialization has completed.
#[must_use]
pub fn try_android_context() -> Option<AndroidContext> {
    *CONTEXT.lock().expect("Android context lock poisoned")
}

/// Run a JNI operation in a local reference frame, attaching the thread if needed.
/// Returns an error when no Java VM has been registered.
#[cfg(target_os = "android")]
pub fn with_env<T>(f: impl FnOnce(&mut Env) -> errors::Result<T>) -> errors::Result<T> {
    registered_vm()?.attach_current_thread(f)
}

/// Run a JNI operation with the registered Android `Context` in a local reference frame.
/// Returns an error when no Java VM or Context has been registered.
#[cfg(target_os = "android")]
pub fn with_context<T>(
    f: impl FnOnce(&mut Env, &JObject) -> errors::Result<T>,
) -> errors::Result<T> {
    let context = try_android_context().ok_or(errors::Error::UninitializedJavaVM)?;
    if context.context().is_null() {
        return Err(errors::Error::NullPtr("Android context"));
    }
    registered_vm()?.attach_current_thread(|env| {
        // SAFETY: registration guarantees the global reference remains live while in use.
        let context = unsafe { JObject::from_raw(env, context.context().cast()) };
        f(env, &context)
    })
}

// The registered Java VM, the upstream API also accepts null pointers.
#[cfg(target_os = "android")]
fn registered_vm() -> errors::Result<JavaVM> {
    try_android_context()
        .filter(|context| !context.vm().is_null())
        .map(AndroidContext::java_vm)
        .ok_or(errors::Error::UninitializedJavaVM)
}

/// Register the [`AndroidContext`].
///
/// # Safety
/// The pointers must be the process's Java VM and a global reference to a Context that stays
/// valid until [`release_android_context`]. It must be called once before other crates use it.
///
/// # Panics
/// When the context was already initialized, after replacing it like upstream.
pub unsafe fn initialize_android_context(java_vm: *mut c_void, context_jobject: *mut c_void) {
    let previous = CONTEXT
        .lock()
        .expect("Android context lock poisoned")
        .replace(AndroidContext {
            java_vm,
            context_jobject,
        });
    assert!(
        previous.is_none(),
        "android context was already initialized"
    );
}

/// Remove the [`AndroidContext`] when the activity is destroyed.
///
/// # Safety
/// Call after [`initialize_android_context`] once all users have stopped using the
/// registered context. Keep the global reference valid until this function returns.
///
/// # Panics
/// When the context was not initialized.
pub unsafe fn release_android_context() {
    let previous = CONTEXT
        .lock()
        .expect("Android context lock poisoned")
        .take();
    assert!(previous.is_some(), "android context was not initialized");
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_and_release() {
        assert!(try_android_context().is_none());
        #[cfg(target_os = "android")]
        assert!(matches!(
            with_context::<()>(|_, _| unreachable!()),
            Err(errors::Error::UninitializedJavaVM)
        ));
        let vm = 0x10 as *mut c_void;
        let context = 0x20 as *mut c_void;
        // SAFETY: the dummy pointers are only stored and compared, never dereferenced.
        unsafe { initialize_android_context(vm, context) };
        let ctx = android_context();
        assert_eq!((ctx.vm(), ctx.context()), (vm, context));
        assert!(try_android_context().is_some());
        assert!(
            // SAFETY: see above, a second initialization replaces the context and panics.
            std::panic::catch_unwind(|| unsafe { initialize_android_context(context, vm) })
                .is_err()
        );
        let ctx = android_context();
        assert_eq!((ctx.vm(), ctx.context()), (context, vm));
        // SAFETY: see above.
        unsafe { release_android_context() };
        assert!(try_android_context().is_none());
        assert!(std::panic::catch_unwind(android_context).is_err());
    }
}
