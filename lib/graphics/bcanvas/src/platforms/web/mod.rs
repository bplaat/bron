/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The web platform, drawing with the 2D context of canvases.

use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d as Context2d, HtmlCanvasElement};

pub(crate) use crate::platforms::web::context::{PlatformCanvasContext, PlatformImage};
pub(crate) use crate::platforms::web::offscreen::PlatformOffscreenCanvas;
#[cfg(feature = "window")]
pub(crate) use crate::platforms::web::window::PlatformCanvas;

mod context;
mod offscreen;
#[cfg(feature = "window")]
mod window;

fn page() -> web_sys::Window {
    web_sys::window().expect("a browser window")
}

/// A canvas outside the page, to draw layers, images and offscreen canvases on.
fn create_canvas(width: u32, height: u32) -> HtmlCanvasElement {
    let canvas: HtmlCanvasElement = page()
        .document()
        .and_then(|document| document.create_element("canvas").ok())
        .expect("a canvas")
        .unchecked_into();
    canvas.set_width(width);
    canvas.set_height(height);
    canvas
}

fn context_2d(canvas: &HtmlCanvasElement) -> Context2d {
    canvas
        .get_context("2d")
        .ok()
        .flatten()
        .expect("a 2D context")
        .unchecked_into()
}
