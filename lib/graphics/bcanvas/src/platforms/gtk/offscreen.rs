/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::c_void;

use super::context::{PlatformCanvasContext, PlatformImage};
use super::headers::*;
use crate::{ConvertedPixels, PixelFormat};

pub(crate) struct PlatformOffscreenCanvas {
    surface: *mut c_void,
    context: *mut c_void,
    storage: Vec<u32>,
    converted: ConvertedPixels,
}

// SAFETY: Cairo image surfaces and their contexts may be used from any thread one at a time,
// and only the canvas owns them.
unsafe impl Send for PlatformOffscreenCanvas {}

impl PlatformOffscreenCanvas {
    /// The format of the pixels the canvas draws into. Cairo ARGB32 words are premultiplied BGRA
    /// bytes in little-endian order.
    pub(crate) const FORMAT: PixelFormat = PixelFormat::PremultipliedBgra;

    pub(crate) fn new(width: u32, height: u32, length: usize) -> Self {
        let mut storage = vec![0; length / 4];
        unsafe {
            let surface = cairo_image_surface_create_for_data(
                storage.as_mut_ptr().cast(),
                0,
                width as i32,
                height as i32,
                (width * 4) as i32,
            );
            assert_eq!(
                cairo_surface_status(surface),
                0,
                "Could not create Cairo bitmap surface"
            );
            let context = cairo_create(surface);
            if cairo_status(context) != 0 {
                cairo_destroy(context);
                cairo_surface_destroy(surface);
                panic!("Could not create Cairo bitmap canvas");
            }
            Self {
                surface,
                context,
                storage,
                converted: ConvertedPixels::default(),
            }
        }
    }

    pub(crate) fn begin_draw(&mut self, scale: f32) -> PlatformCanvasContext {
        self.converted.clear();
        unsafe {
            cairo_save(self.context);
            cairo_scale(self.context, f64::from(scale), f64::from(scale));
            PlatformCanvasContext::new(self.context)
        }
    }

    pub(crate) fn end_draw(&mut self) {
        unsafe { cairo_restore(self.context) };
    }

    /// An image of the pixels to draw into another canvas, which Cairo draws right away.
    pub(crate) fn image(&mut self, width: u32, height: u32) -> PlatformImage {
        unsafe { cairo_surface_flush(self.surface) };
        PlatformImage::of_surface(width, height, self.surface)
    }

    pub(crate) fn pixels(&mut self, format: PixelFormat) -> &[u8] {
        unsafe { cairo_surface_flush(self.surface) };
        let storage = unsafe {
            std::slice::from_raw_parts(self.storage.as_ptr().cast(), self.storage.len() * 4)
        };
        self.converted.get(storage, Self::FORMAT, format)
    }
}

impl Drop for PlatformOffscreenCanvas {
    fn drop(&mut self) {
        unsafe {
            cairo_destroy(self.context);
            cairo_surface_destroy(self.surface);
        }
    }
}
