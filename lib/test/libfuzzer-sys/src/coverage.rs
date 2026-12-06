/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Coverage from the SanitizerCoverage inline 8-bit counters, each counts how often an edge ran.

#![allow(unsafe_code)]

use std::sync::Mutex;

/// The counter arrays of the instrumented modules, as start address and length.
static REGIONS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

/// Called by each instrumented module before `main` with its counter array.
#[unsafe(no_mangle)]
extern "C" fn __sanitizer_cov_8bit_counters_init(start: *mut u8, stop: *mut u8) {
    if let Ok(mut regions) = REGIONS.lock() {
        regions.push((
            start as usize,
            (stop as usize).saturating_sub(start as usize),
        ));
    }
}

/// Called with the PC tables when built with `-sanitizer-coverage-pc-table`, they are unused.
#[unsafe(no_mangle)]
const extern "C" fn __sanitizer_cov_pcs_init(_start: *const usize, _stop: *const usize) {}

/// The hit count buckets of AFL and libFuzzer, so loops count as new once per magnitude.
const fn bucket(count: u8) -> u8 {
    match count {
        0 => 0,
        1 => 1 << 0,
        2 => 1 << 1,
        3 => 1 << 2,
        4..=7 => 1 << 3,
        8..=15 => 1 << 4,
        16..=31 => 1 << 5,
        32..=127 => 1 << 6,
        128.. => 1 << 7,
    }
}

pub(crate) struct Coverage {
    regions: Vec<(usize, usize)>,
    /// The hit count buckets seen per counter
    seen: Vec<Vec<u8>>,
    features: usize,
}

impl Coverage {
    pub(crate) fn new() -> Self {
        let regions = REGIONS
            .lock()
            .map(|regions| regions.clone())
            .unwrap_or_default();
        let seen = regions.iter().map(|&(_, len)| vec![0; len]).collect();
        Self {
            regions,
            seen,
            features: 0,
        }
    }

    /// The number of instrumented edges, zero without coverage.
    pub(crate) fn edges(&self) -> usize {
        self.regions.iter().map(|&(_, len)| len).sum()
    }

    /// The number of seen edge and hit count bucket pairs.
    pub(crate) const fn features(&self) -> usize {
        self.features
    }

    /// Clears the counters before an input runs.
    pub(crate) fn reset(&mut self) {
        for &(start, len) in &self.regions {
            // SAFETY: the instrumented module registered `len` writable counters at `start`,
            // which live as long as the process.
            unsafe { std::ptr::write_bytes(start as *mut u8, 0, len) };
        }
    }

    /// Records the counters after an input ran, returns whether it reached a new feature.
    pub(crate) fn update(&mut self) -> bool {
        let features = self.features;
        for (&(start, len), seen) in self.regions.iter().zip(&mut self.seen) {
            // SAFETY: see reset, the target finished running so nothing writes them now.
            let counters = unsafe { std::slice::from_raw_parts(start as *const u8, len) };
            // Most counters stay zero, so skip them eight at a time
            let (words, _) = counters.as_chunks::<8>();
            for (index, word) in words.iter().enumerate() {
                if u64::from_ne_bytes(*word) != 0 {
                    self.features += record(word, &mut seen[index * 8..]);
                }
            }
            let tail = words.len() * 8;
            self.features += record(&counters[tail..], &mut seen[tail..]);
        }
        self.features != features
    }
}

/// Marks the hit count buckets of `counters` as seen, returns how many were new.
fn record(counters: &[u8], seen: &mut [u8]) -> usize {
    let mut new = 0;
    for (&count, seen) in counters.iter().zip(seen) {
        let bucket = bucket(count);
        if *seen & bucket != bucket {
            *seen |= bucket;
            new += 1;
        }
    }
    new
}
