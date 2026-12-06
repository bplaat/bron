/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::process;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::monitor;

static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static REPORTING: AtomicBool = AtomicBool::new(false);

/// Limits the bytes the process may have allocated at once.
pub(crate) fn set_limit(limit: usize) {
    LIMIT.store(limit, Ordering::Relaxed);
}

/// The system allocator, which reports the running input when the allocated memory exceeds the
/// `-malloc_limit_mb` limit, installed by [`fuzz_target!`](crate::fuzz_target).
#[doc(hidden)]
pub struct Allocator;

impl Allocator {
    fn grow(size: usize) {
        let live = LIVE.fetch_add(size, Ordering::Relaxed).saturating_add(size);
        // Reporting allocates as well, so only the first excess reports
        if live > LIMIT.load(Ordering::Relaxed) && !REPORTING.swap(true, Ordering::Relaxed) {
            eprintln!(
                "oom: an input allocated more than {} MiB at:\n{}",
                LIMIT.load(Ordering::Relaxed) >> 20,
                std::backtrace::Backtrace::force_capture()
            );
            monitor::report_current("oom");
            process::exit(1);
        }
    }

    fn shrink(size: usize) {
        LIVE.fetch_sub(size, Ordering::Relaxed);
    }
}

// SAFETY: every call is forwarded to the system allocator with the same arguments, only the live
// byte count is tracked around it.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::grow(layout.size());
        // SAFETY: the caller upholds the GlobalAlloc::alloc contract.
        let ptr = unsafe { System.alloc(layout) };
        if ptr.is_null() {
            Self::shrink(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::grow(layout.size());
        // SAFETY: the caller upholds the GlobalAlloc::alloc_zeroed contract.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if ptr.is_null() {
            Self::shrink(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds the GlobalAlloc::dealloc contract.
        unsafe { System.dealloc(ptr, layout) };
        Self::shrink(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size > layout.size() {
            Self::grow(new_size - layout.size());
        }
        // SAFETY: the caller upholds the GlobalAlloc::realloc contract.
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if new_ptr.is_null() {
            if new_size > layout.size() {
                Self::shrink(new_size - layout.size());
            }
        } else if new_size < layout.size() {
            Self::shrink(layout.size() - new_size);
        }
        new_ptr
    }
}
