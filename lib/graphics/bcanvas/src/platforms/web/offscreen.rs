/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(unsafe_code)]

use web_sys::{ContextAttributes2d, HtmlCanvasElement};

use super::context::{PlatformCanvasContext, PlatformImage};
use super::{context_2d, create_canvas};
use crate::{ConvertedPixels, PixelFormat};

/// A bitmap drawn on a canvas outside the page.
pub(crate) struct PlatformOffscreenCanvas {
    canvas: HtmlCanvasElement,
    storage: Vec<u8>,
    // Whether the canvas drew pixels that `storage` does not have yet.
    dirty: bool,
    converted: ConvertedPixels,
}

// SAFETY: The page runs the program on one thread, so the canvas is never used concurrently.
unsafe impl Send for PlatformOffscreenCanvas {}

impl PlatformOffscreenCanvas {
    /// The format of the pixels the canvas draws into. `ImageData` has the straight-alpha RGBA
    /// pixels of the canvas.
    pub(crate) const FORMAT: PixelFormat = PixelFormat::Rgba;

    pub(crate) fn new(width: u32, height: u32, length: usize) -> Self {
        let canvas = create_canvas(width, height);
        // Its pixels are read back after drawing, which a canvas in memory does without
        // waiting for the GPU. The first context sets the option.
        let options = ContextAttributes2d::new();
        options.set_will_read_frequently(true);
        let _ = canvas.get_context_with_context_options("2d", &options);
        Self {
            canvas,
            storage: vec![0; length],
            dirty: false,
            converted: ConvertedPixels::default(),
        }
    }

    pub(crate) fn begin_draw(&mut self, scale: f32) -> PlatformCanvasContext {
        self.dirty = true;
        self.converted.clear();
        let (width, height) = (self.canvas.width(), self.canvas.height());
        PlatformCanvasContext::new(&self.canvas, width, height, scale)
    }

    /// The context ended the drawing when it was dropped.
    pub(crate) const fn end_draw(&mut self) {}

    /// An image of the pixels to draw into another canvas.
    pub(crate) fn image(&mut self, width: u32, height: u32) -> PlatformImage {
        PlatformImage::of_canvas(width, height, self.canvas.clone())
    }

    pub(crate) fn pixels(&mut self, format: PixelFormat) -> &[u8] {
        if std::mem::take(&mut self.dirty) {
            let (width, height) = (self.canvas.width() as i32, self.canvas.height() as i32);
            if let Ok(data) = context_2d(&self.canvas).get_image_data(0, 0, width, height) {
                // The pixels are copied out of the page once, into the storage.
                self.storage = data.data().0;
            }
        }
        self.converted.get(&self.storage, Self::FORMAT, format)
    }
}
