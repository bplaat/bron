/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The DLL that the toolchain test loads with `LoadLibrary` after it started, which the Windows XP
//! loader gives no static TLS, in the thread of the program and threads of its own.

use std::cell::Cell;
use std::collections::HashMap;
use std::thread;

thread_local! {
    static LOCAL: Cell<usize> = const { Cell::new(0) };
}

/// Returns the number of failed checks.
#[unsafe(no_mangle)]
pub extern "C" fn test_thread_locals() -> u32 {
    // The random keys of a hash map are thread locals
    let map = (0..100).map(|i| (i, i * 2)).collect::<HashMap<_, _>>();
    LOCAL.set(5);
    let spawned = (1..=4)
        .map(|i| {
            thread::spawn(move || {
                let fresh = LOCAL.get() == 0;
                LOCAL.set(i);
                (fresh && LOCAL.get() == i, thread::current().id())
            })
        })
        .map(|handle| handle.join().unwrap_or((false, thread::current().id())))
        .collect::<Vec<_>>();
    [
        map.get(&42) == Some(&84),
        LOCAL.get() == 5,
        spawned.iter().all(|&(ok, id)| ok && id != thread::current().id()),
    ]
    .into_iter()
    .filter(|ok| !ok)
    .count() as u32
}
