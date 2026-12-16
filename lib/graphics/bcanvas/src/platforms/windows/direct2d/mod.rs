/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Direct2D and DirectWrite backend. Direct2D 1.0 lacks the composite operations, blend
//! modes and primitive blends of 1.1. There every target and layer draws into the pixels of a
//! GDI bitmap, so those operations composite in software.

use windows_core::raw::ComPtr;

pub(crate) use self::context::{Context, ImageCache};
pub(crate) use self::target::{OffscreenTarget, WindowTarget};

mod context;
mod headers;
mod target;

/// Whether Direct2D and DirectWrite load and create their factories.
#[cfg(any(target_vendor = "winxp", target_vendor = "win7", test))]
pub(crate) fn available() -> bool {
    unsafe { headers::ID2D1Factory::new().is_ok() && headers::IDWriteFactory::new().is_ok() }
}

/// Whether a factory only has Direct2D 1.0. The normal Windows targets need Windows 10, which
/// has Direct2D 1.1.
#[cfg(not(any(target_vendor = "winxp", target_vendor = "win7", test)))]
const fn legacy(_: &ComPtr<headers::ID2D1Factory>) -> bool {
    false
}

/// Whether a factory only has Direct2D 1.0, like on Windows Vista and Windows 7 without the
/// platform update. The tests emulate it when `BCANVAS_TEST_D2D10` is set.
#[cfg(any(target_vendor = "winxp", target_vendor = "win7", test))]
fn legacy(factory: &ComPtr<headers::ID2D1Factory>) -> bool {
    (cfg!(test) && std::env::var_os("BCANVAS_TEST_D2D10").is_some())
        || !factory.supports(&headers::IID_ID2D1_FACTORY1)
}
