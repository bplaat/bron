/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The WebGPU context of a bwindow canvas. The browser presents its texture after every task.

use std::cell::Cell;

use web_sys::{GpuCanvasAlphaMode, GpuCanvasConfiguration, GpuCanvasContext, HtmlCanvasElement};

use super::*;

pub(crate) type Factory = ();

pub(crate) struct Surface {
    canvas: HtmlCanvasElement,
    context: GpuCanvasContext,
    format: Cell<TextureFormat>,
    // The physical size of the window, which follows its resizes.
    size: Rc<Cell<(u32, u32)>>,
}

impl Surface {
    pub(crate) fn new(
        attachment: &bwindow::WindowAttachment,
        _: &mut Option<Factory>,
    ) -> Result<Self> {
        gpu_device().ok_or_else(|| Error("WebGPU device unavailable".into()))?;
        let canvas = unsafe { attachment.content_handle() }
            .and_then(bwindow::NativeContentHandle::web_canvas)
            .ok_or_else(|| Error("WebGPU requires a web window".into()))?;
        let context = canvas
            .get_context("webgpu")
            .ok()
            .flatten()
            .ok_or_else(|| Error("The canvas has no WebGPU context".into()))?
            .unchecked_into();
        let size = Rc::new(Cell::new(attachment.web_size()));
        let resized = size.clone();
        attachment.on_resize(move |width, height| resized.set((width, height)));
        Ok(Self {
            canvas,
            context,
            format: Cell::new(TextureFormat::Bgra8Unorm),
            size,
        })
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        self.size.get()
    }
}

/// The canvas format without its sRGB view.
const fn canvas_format(format: TextureFormat) -> TextureFormat {
    match format {
        TextureFormat::Rgba8UnormSrgb => TextureFormat::Rgba8Unorm,
        TextureFormat::Bgra8UnormSrgb => TextureFormat::Bgra8Unorm,
        other => other,
    }
}

impl Context {
    pub(crate) fn with_surface(_: &Surface) -> Result<Rc<Self>> {
        Self::new()
    }

    /// The canvas format of the browser and its sRGB view.
    pub(crate) fn formats(&self, _: &Surface) -> Result<Vec<TextureFormat>> {
        let preferred = web_sys::window()
            .expect("a browser window")
            .navigator()
            .gpu()
            .get_preferred_canvas_format();
        Ok(if preferred == GpuTextureFormat::Rgba8unorm {
            vec![TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm]
        } else {
            vec![TextureFormat::Bgra8UnormSrgb, TextureFormat::Bgra8Unorm]
        })
    }

    pub(crate) fn configure(&self, surface: &Surface, config: &SurfaceConfiguration) -> Result<()> {
        surface.canvas.set_width(config.width);
        surface.canvas.set_height(config.height);
        let base = canvas_format(config.format);
        let native = GpuCanvasConfiguration::new(&self.device, texture_format(base));
        native.set_alpha_mode(GpuCanvasAlphaMode::Opaque);
        if base != config.format {
            native
                .set_view_formats(&[JsValue::from(texture_format(config.format)).unchecked_into()]);
        }
        surface
            .context
            .configure(&native)
            .map_err(|_| Error("Configure the canvas".into()))?;
        surface.format.set(config.format);
        Ok(())
    }

    pub(crate) fn acquire(
        &self,
        surface: &Surface,
    ) -> std::result::Result<(Texture, bool), CurrentSurfaceTexture> {
        let texture = surface
            .context
            .get_current_texture()
            .map_err(|_| CurrentSurfaceTexture::Lost)?;
        let texture = Texture::new(texture, texture_format(surface.format.get()), false)
            .map_err(|_| CurrentSurfaceTexture::Lost)?;
        Ok((texture, false))
    }

    pub(crate) const fn present(&self, _: &Surface, _: &Texture) -> Result<()> {
        Ok(())
    }
}
