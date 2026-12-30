/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use core::ffi::c_void;
use core::ptr::null_mut;

use crate::GUID;
use crate::raw::{ComInterface, ComPtr};

const CLSCTX_INPROC_SERVER: u32 = 1;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoCreateInstance(
        class: *const GUID,
        outer: *mut c_void,
        context: u32,
        iid: *const GUID,
        object: *mut *mut c_void,
    ) -> i32;
}

/// Creates an instance of an in-process COM class and returns the requested interface.
///
/// The calling thread must already be initialized for COM in an apartment supported by the
/// class.
pub fn create_instance<T: ComInterface>(class: &GUID) -> Result<ComPtr<T>, i32> {
    // SAFETY: CoCreateInstance writes an owned reference to the interface of T::IID, which is T.
    unsafe {
        ComPtr::create(|object: *mut *mut T| {
            CoCreateInstance(
                class,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &T::IID,
                object.cast(),
            )
        })
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::IUnknownVtbl;

    #[repr(C)]
    struct IUnknown {
        vtable: *const IUnknownVtbl,
    }

    // SAFETY: This is the SDK IID for IUnknown.
    unsafe impl ComInterface for IUnknown {
        const IID: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
    }

    #[test]
    fn create_instance_creates_registered_classes_only() {
        let _apartment = crate::init_sta().expect("COM apartment");
        // CLSID_ShellLink is an in-process class of every Windows version.
        let shell_link = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
        assert!(create_instance::<IUnknown>(&shell_link).is_ok());
        const REGDB_E_CLASSNOTREG: i32 = 0x80040154u32 as i32;
        assert_eq!(
            create_instance::<IUnknown>(&GUID::from_u128(1)).err(),
            Some(REGDB_E_CLASSNOTREG)
        );
    }
}
