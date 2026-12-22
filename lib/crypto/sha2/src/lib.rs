/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [sha2](https://crates.io/crates/sha2) crate
//!
//! Disable default features for `no_std` support. CPU acceleration then uses compile-time
//! target features instead of runtime detection.

#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub use sha256::Sha256;
pub use sha512::Sha512;

mod sha256;
mod sha512;
