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
    #[cfg(not(target_vendor = "win7"))]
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
#[cfg(not(target_vendor = "win7"))]
pub fn init_mta() -> Result<()> {
    let mut cookie = null_mut();
    // SAFETY: The cookie is a valid out pointer; the usage is intentionally never released.
    unsafe { CoIncrementMTAUsage(&mut cookie) }.ok()
}

/// Initializes COM for apartment-agnostic code and keeps the multithreaded apartment alive for the
/// rest of the process. Windows Vista and 7 have no `CoIncrementMTAUsage`, there a thread that
/// stays in the multithreaded apartment keeps it alive.
#[cfg(target_vendor = "win7")]
pub fn init_mta() -> Result<()> {
    win7::init_mta()
}

#[cfg(target_vendor = "win7")]
mod win7 {
    use core::ffi::c_void;
    use core::ptr::{null, null_mut};
    use core::sync::atomic::{AtomicI32, AtomicU8, Ordering};

    use windows_strings::w;

    use super::CoInitializeEx;
    use crate::{HRESULT, Result, WIN32_ERROR};

    const COINIT_MULTITHREADED: u32 = 0;
    const INFINITE: u32 = u32::MAX;

    // Whether the keeper thread was not started, is starting or entered the apartment
    const NOT_STARTED: u8 = 0;
    const STARTING: u8 = 1;
    const STARTED: u8 = 2;
    static KEEPER: AtomicU8 = AtomicU8::new(NOT_STARTED);
    // The result of the keeper thread entering the apartment
    static KEEPER_RESULT: AtomicI32 = AtomicI32::new(0);

    type IncrementMtaUsage = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    type ThreadProc = unsafe extern "system" fn(*mut c_void) -> u32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetLastError() -> u32;
        fn CreateEventW(
            attributes: *const c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn SetEvent(event: *mut c_void) -> i32;
        fn CreateThread(
            attributes: *const c_void,
            stack_size: usize,
            start: ThreadProc,
            parameter: *mut c_void,
            flags: u32,
            id: *mut u32,
        ) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn SwitchToThread() -> i32;
        fn Sleep(milliseconds: u32);
    }

    pub(super) fn init_mta() -> Result<()> {
        // SAFETY: ole32 is linked, so it stays loaded, and the names are null-terminated.
        let increment = unsafe {
            GetProcAddress(
                GetModuleHandleW(w!("ole32.dll").as_ptr()),
                c"CoIncrementMTAUsage".as_ptr().cast(),
            )
        };
        if !increment.is_null() {
            // SAFETY: The export has this signature.
            let increment =
                unsafe { core::mem::transmute::<*mut c_void, IncrementMtaUsage>(increment) };
            let mut cookie = null_mut();
            // SAFETY: The cookie is a valid out pointer; the usage is intentionally never
            // released.
            return unsafe { increment(&mut cookie) }.ok();
        }

        if KEEPER
            .compare_exchange(NOT_STARTED, STARTING, Ordering::Acquire, Ordering::Acquire)
            .is_ok()
        {
            KEEPER_RESULT.store(start_keeper().0, Ordering::Relaxed);
            KEEPER.store(STARTED, Ordering::Release);
        }
        while KEEPER.load(Ordering::Acquire) != STARTED {
            // SAFETY: Always safe to call.
            unsafe { SwitchToThread() };
        }
        HRESULT(KEEPER_RESULT.load(Ordering::Relaxed)).ok()
    }

    // Starts the thread that keeps the apartment alive and waits until it entered it.
    fn start_keeper() -> HRESULT {
        // SAFETY: A manual-reset event without attributes or name.
        let entered = unsafe { CreateEventW(null(), 1, 0, null()) };
        if entered.is_null() {
            // SAFETY: Always safe to call.
            return WIN32_ERROR(unsafe { GetLastError() }).to_hresult();
        }
        // SAFETY: The event outlives the wait for the thread to set it.
        let thread = unsafe { CreateThread(null(), 0, keeper, entered, 0, null_mut()) };
        let result = if thread.is_null() {
            // SAFETY: Always safe to call.
            WIN32_ERROR(unsafe { GetLastError() }).to_hresult()
        } else {
            // SAFETY: Both handles are owned here; the thread sets the event before it waits.
            unsafe {
                WaitForSingleObject(entered, INFINITE);
                CloseHandle(thread);
            }
            HRESULT(KEEPER_RESULT.load(Ordering::Relaxed))
        };
        // SAFETY: The event is owned here and no longer used by the thread.
        unsafe { CloseHandle(entered) };
        result
    }

    // Enters the multithreaded apartment and stays in it for the rest of the process.
    unsafe extern "system" fn keeper(entered: *mut c_void) -> u32 {
        // SAFETY: The reserved argument must be null.
        let result = unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED) };
        KEEPER_RESULT.store(result.0, Ordering::Relaxed);
        // SAFETY: The starting thread keeps the event open until this sets it.
        unsafe { SetEvent(entered) };
        if result.is_ok() {
            loop {
                // SAFETY: Always safe to call.
                unsafe { Sleep(INFINITE) };
            }
        }
        0
    }

    // MARK: Tests
    #[cfg(test)]
    mod tests {
        use super::*;

        const APTTYPE_MTA: i32 = 1;
        const APTTYPEQUALIFIER_IMPLICIT_MTA: i32 = 1;

        #[link(name = "ole32")]
        unsafe extern "system" {
            fn CoGetApartmentType(kind: *mut i32, qualifier: *mut i32) -> HRESULT;
        }

        #[test]
        fn keeper_puts_threads_without_com_in_the_mta() {
            assert_eq!(start_keeper(), HRESULT(0));
            std::thread::spawn(|| {
                let (mut kind, mut qualifier) = (0, 0);
                // SAFETY: Both out pointers are writable.
                unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }
                    .ok()
                    .expect("implicit MTA");
                assert_eq!(
                    (kind, qualifier),
                    (APTTYPE_MTA, APTTYPEQUALIFIER_IMPLICIT_MTA)
                );
            })
            .join()
            .expect("thread");
        }
    }
}

// MARK: Tests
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
