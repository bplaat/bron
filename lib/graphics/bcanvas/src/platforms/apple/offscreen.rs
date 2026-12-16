/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::context::{PlatformCanvasContext, PlatformImage, Resources};
use super::headers::*;
use crate::{ConvertedPixels, PixelFormat};

pub(crate) struct PlatformOffscreenCanvas {
    context: CGContextRef,
    storage: Vec<u8>,
    converted: ConvertedPixels,
    resources: Resources,
}

// SAFETY: The bitmap context and Core Foundation objects may be used from any thread one at a
// time. The shared text style cache only leaves the canvas in the contexts of `draw`, which
// borrows it mutably, so every reference moves with the canvas.
unsafe impl Send for PlatformOffscreenCanvas {}

impl PlatformOffscreenCanvas {
    /// The format of the pixels the canvas draws into. The bitmap context draws premultiplied BGRA
    /// pixels.
    pub(crate) const FORMAT: PixelFormat = PixelFormat::PremultipliedBgra;

    pub(crate) fn new(width: u32, height: u32, length: usize) -> Self {
        let mut storage = vec![0; length];
        unsafe {
            let space = srgb_color_space();
            let context = CGBitmapContextCreate(
                storage.as_mut_ptr().cast(),
                width as usize,
                height as usize,
                8,
                width as usize * 4,
                space,
                // Premultiplied alpha first in little endian 32-bit pixels is BGRA in memory.
                K_CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST | K_CG_BITMAP_BYTE_ORDER_32_LITTLE,
            );
            assert!(!context.is_null(), "Could not create bitmap canvas");
            CGContextTranslateCTM(context, 0.0, f64::from(height));
            CGContextScaleCTM(context, 1.0, -1.0);
            Self {
                context,
                storage,
                converted: ConvertedPixels::default(),
                resources: Resources::default(),
            }
        }
    }

    pub(crate) fn begin_draw(&mut self, scale: f32) -> PlatformCanvasContext {
        self.converted.clear();
        unsafe {
            CGContextSaveGState(self.context);
            CGContextScaleCTM(self.context, f64::from(scale), f64::from(scale));
            PlatformCanvasContext::new(self.context, self.resources.clone())
        }
    }

    pub(crate) fn end_draw(&mut self) {
        unsafe { CGContextRestoreGState(self.context) };
    }

    /// An image of the pixels to draw into another canvas.
    pub(crate) fn image(&mut self, width: u32, height: u32) -> PlatformImage {
        unsafe { CGContextFlush(self.context) };
        PlatformImage::snapshot(width, height, self.context)
    }

    pub(crate) fn pixels(&mut self, format: PixelFormat) -> &[u8] {
        unsafe { CGContextFlush(self.context) };
        self.converted.get(&self.storage, Self::FORMAT, format)
    }
}

impl Drop for PlatformOffscreenCanvas {
    fn drop(&mut self) {
        unsafe { CGContextRelease(self.context) };
    }
}
