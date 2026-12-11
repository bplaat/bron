/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(unsafe_code)]

use web_sys::HtmlCanvasElement;

use super::context::PlatformCanvasContext;
use super::{context_2d, create_canvas};

/// A bitmap drawn on a canvas outside the page.
pub(crate) struct PlatformOffscreenCanvas {
    canvas: HtmlCanvasElement,
    output: Vec<u8>,
    dirty: bool,
}

// SAFETY: The page runs the program on one thread, so the canvas is never used concurrently.
unsafe impl Send for PlatformOffscreenCanvas {}

impl PlatformOffscreenCanvas {
    pub(crate) fn new(width: u32, height: u32, length: usize) -> Self {
        Self {
            canvas: create_canvas(width, height),
            output: vec![0; length],
            dirty: false,
        }
    }

    pub(crate) fn begin_draw(&mut self, scale: f32) -> PlatformCanvasContext {
        self.dirty = true;
        let (width, height) = (self.canvas.width(), self.canvas.height());
        PlatformCanvasContext::new(&self.canvas, width, height, scale)
    }

    /// The context ended the drawing when it was dropped.
    pub(crate) const fn end_draw(&mut self) {}

    /// `ImageData` has the straight-alpha RGBA pixels of the canvas.
    pub(crate) fn pixels(&mut self) -> &[u8] {
        if self.dirty {
            let (width, height) = (self.canvas.width() as i32, self.canvas.height() as i32);
            if let Ok(data) = context_2d(&self.canvas).get_image_data(0, 0, width, height) {
                let pixels = data.data();
                let length = self.output.len().min(pixels.len());
                self.output[..length].copy_from_slice(&pixels[..length]);
            }
            self.dirty = false;
        }
        &self.output
    }
}
