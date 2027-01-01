/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_family = "wasm"
)))]
mod none;
#[cfg(target_family = "wasm")]
mod web;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "android")]
pub(crate) use android::Backend;
#[cfg(target_vendor = "apple")]
pub(crate) use apple::Backend;
#[cfg(target_os = "linux")]
pub(crate) use linux::Backend;
#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_family = "wasm"
)))]
pub(crate) use none::Backend;
#[cfg(target_family = "wasm")]
pub(crate) use web::Backend;
#[cfg(windows)]
pub(crate) use windows::Backend;
