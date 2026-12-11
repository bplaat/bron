/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The page has no threads, so the computer searches on the main thread once the page painted.

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

fn page() -> web_sys::Window {
    web_sys::window().expect("a browser window")
}

/// Run a callback after the page painted its next frame: the frame callback runs before the
/// paint, so it waits on a timer for the task after it.
pub(crate) fn after_paint(callback: impl FnOnce() + 'static) {
    let _ = page().request_animation_frame(
        Closure::once_into_js(move || {
            let _ =
                page().set_timeout_with_callback(Closure::once_into_js(callback).unchecked_ref());
        })
        .unchecked_ref(),
    );
}
