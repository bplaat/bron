/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::rc::Rc;
use std::sync::Arc;

use crate::platforms::PlatformImage;

/// A premultiplied sRGB BGRA8 bitmap that canvases draw with `draw_image`, which shares its
/// pixels.
#[derive(Clone)]
pub struct CanvasImage {
    pub(super) image: Rc<PlatformImage>,
    pub(super) pixels: Arc<[u8]>,
}

impl CanvasImage {
    /// Create an image from tightly packed, row-major, premultiplied sRGB BGRA8 pixels.
    ///
    /// # Panics
    /// Panics if the dimensions are zero or do not match the pixel data.
    pub fn from_premultiplied_bgra(width: u32, height: u32, pixels: Arc<[u8]>) -> Self {
        assert!(width > 0 && height > 0, "image dimensions must be nonzero");
        assert_eq!(
            Some(pixels.len()),
            (width as usize)
                .checked_mul(height as usize)
                .and_then(|pixels| pixels.checked_mul(4)),
            "image pixels must match the dimensions"
        );
        Self {
            image: Rc::new(PlatformImage::new(width, height, pixels.clone())),
            pixels,
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.image.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.image.height
    }
}
