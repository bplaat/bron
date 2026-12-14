/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Handler objects and memory streams for shell integration tests.

use std::ffi::c_void;
use std::ptr::{from_ref, null_mut};

use windows_core::GUID;
use windows_core::raw::{ComPtr, IUnknownVtbl};

use crate::headers::*;

#[link(name = "shlwapi")]
unsafe extern "system" {
    fn SHCreateMemStream(bytes: *const u8, size: u32) -> *mut c_void;
}

/// Creates a handler through the class factory of this library.
pub(crate) fn create(clsid: &GUID, iid: &GUID) -> ComPtr<c_void> {
    // SAFETY: The GUIDs are valid and both outputs are owned references with an IUnknown prefix.
    unsafe {
        let factory = ComPtr::<c_void>::create(|out| {
            crate::DllGetClassObject(
                from_ref(clsid).cast(),
                from_ref(&IID_ICLASS_FACTORY).cast(),
                out,
            )
        })
        .expect("class factory");
        let vtable = &**factory.as_ptr().cast::<*const crate::IClassFactoryVtbl>();
        ComPtr::create(|out| (vtable.CreateInstance)(factory.as_raw(), null_mut(), iid, out))
            .expect("handler")
    }
}

/// Copies bytes into a new memory stream.
pub(crate) fn memory_stream(bytes: &[u8]) -> ComPtr<IStream> {
    // SAFETY: The API copies the bytes and transfers a reference to the stream.
    unsafe { ComPtr::from_raw(SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32).cast()) }
        .expect("memory stream")
}

/// The reference count of an object, measured with a balanced temporary reference.
pub(crate) fn references<T>(object: &ComPtr<T>) -> u32 {
    // SAFETY: The owned reference keeps the object live through both calls.
    unsafe {
        let vtable = &**object.as_ptr().cast::<*const IUnknownVtbl>();
        (vtable.AddRef)(object.as_raw());
        (vtable.Release)(object.as_raw())
    }
}
