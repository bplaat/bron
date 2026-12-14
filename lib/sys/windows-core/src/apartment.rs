/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::null_mut;

use crate::{HRESULT, Result};

const COINIT_APARTMENTTHREADED: u32 = 2;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> HRESULT;
    fn CoUninitialize();
    fn CoIncrementMTAUsage(cookie: *mut *mut c_void) -> HRESULT;
}

/// Keeps the calling thread's COM single-threaded apartment initialized.
///
/// The apartment is uninitialized when this value is dropped. COM interface values created in the
/// apartment must be dropped first.
///
/// ```compile_fail
/// fn require_send<T: Send>() {}
/// require_send::<windows_core::StaApartment>();
/// ```
#[must_use = "dropping this value uninitializes the COM apartment"]
pub struct StaApartment(PhantomData<*mut ()>);

impl Drop for StaApartment {
    fn drop(&mut self) {
        // SAFETY: Each successful initialization, including S_FALSE, owns one
        // uninitialization, and this value cannot leave its thread.
        unsafe { CoUninitialize() };
    }
}

/// Initializes the calling thread as a COM single-threaded apartment (STA).
pub fn init_sta() -> Result<StaApartment> {
    // SAFETY: The reserved argument must be null.
    unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED) }.ok()?;
    Ok(StaApartment(PhantomData))
}

/// Initializes COM for apartment-agnostic code and keeps the multithreaded apartment alive for the
/// rest of the process.
pub fn init_mta() -> Result<()> {
    let mut cookie = null_mut();
    // SAFETY: The cookie is a valid out pointer; the usage is intentionally never released.
    unsafe { CoIncrementMTAUsage(&mut cookie) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sta_nests_and_mta_works_from_any_thread() {
        let outer = init_sta().expect("STA");
        drop(init_sta().expect("nested STA"));
        init_mta().expect("MTA usage from an STA thread");
        drop(outer);

        std::thread::spawn(|| {
            init_mta().expect("MTA usage");
            const COINIT_MULTITHREADED: u32 = 0;
            // SAFETY: The reserved argument must be null.
            unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED) }
                .ok()
                .expect("MTA");
            let changed = HRESULT(0x8001_0106_u32 as i32);
            assert_eq!(init_sta().err().map(|error| error.code()), Some(changed));
            // SAFETY: Balances the successful initialization above.
            unsafe { CoUninitialize() };
            drop(init_sta().expect("STA after leaving the MTA"));
        })
        .join()
        .unwrap();
    }
}
