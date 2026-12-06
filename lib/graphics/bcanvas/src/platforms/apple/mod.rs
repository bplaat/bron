/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

pub(crate) use crate::platforms::apple::context::{PlatformCanvasContext, PlatformImage};
pub(crate) use crate::platforms::apple::offscreen::PlatformOffscreenCanvas;
#[cfg(feature = "window")]
pub(crate) use crate::platforms::apple::window::PlatformCanvas;

mod context;
mod headers;
mod offscreen;
#[cfg(feature = "window")]
mod window;
