/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::Cell;

use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

use super::*;

pub(super) struct Current {
    #[cfg(feature = "window")]
    canvas: HtmlCanvasElement,
    #[cfg(feature = "window")]
    size: Rc<Cell<(u32, u32)>>,
    context: WebGl2RenderingContext,
    base_vertex: Option<js_sys::Function>,
}

impl Current {
    fn new(
        canvas: HtmlCanvasElement,
        #[cfg(feature = "window")] size: Rc<Cell<(u32, u32)>>,
    ) -> Result<Self> {
        let options = js_sys::Object::new();
        for name in ["antialias", "alpha", "depth"] {
            js_sys::Reflect::set(&options, &name.into(), &JsValue::FALSE)
                .map_err(|_| Error("Set WebGL options".into()))?;
        }
        let context = canvas
            .get_context_with_context_options("webgl2", &options)
            .ok()
            .flatten()
            .ok_or_else(|| Error("WebGL2 unavailable".into()))?
            .unchecked_into::<WebGl2RenderingContext>();
        let base_vertex = context
            .get_extension("WEBGL_draw_instanced_base_vertex_base_instance")
            .ok()
            .flatten()
            .and_then(|ext| {
                let function = js_sys::Reflect::get(
                    &ext,
                    &"drawElementsInstancedBaseVertexBaseInstanceWEBGL".into(),
                )
                .ok()?
                .dyn_into::<js_sys::Function>()
                .ok()?;
                Some(function.bind0(&ext))
            });
        Ok(Self {
            #[cfg(feature = "window")]
            canvas,
            #[cfg(feature = "window")]
            size,
            context,
            base_vertex,
        })
    }
    pub(super) fn headless() -> Result<Self> {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.create_element("canvas").ok())
            .ok_or_else(|| Error("Cannot create WebGL canvas".into()))?
            .unchecked_into();
        Self::new(
            canvas,
            #[cfg(feature = "window")]
            Rc::new(Cell::new((0, 0))),
        )
    }
    pub(super) fn load(&self) -> Result<Context> {
        Ok(Context(self.context.clone()))
    }
    pub(super) fn make_current(&self) -> Result<()> {
        if self.context.is_context_lost() {
            return Err(Error("WebGL2 context lost".into()));
        }
        Ok(())
    }
    pub(super) fn base_vertex(
        &self,
        count: i32,
        kind: u32,
        offset: i32,
        instances: i32,
        base: i32,
    ) -> bool {
        self.base_vertex.as_ref().is_some_and(|f| {
            f.call7(
                &JsValue::NULL,
                &gl::TRIANGLES.into(),
                &count.into(),
                &kind.into(),
                &offset.into(),
                &instances.into(),
                &base.into(),
                &0.into(),
            )
            .is_ok()
        })
    }
}
#[cfg(feature = "window")]
impl Current {
    pub(super) fn window(attachment: &bwindow::WindowAttachment) -> Result<Self> {
        let canvas = unsafe { attachment.content_handle() }
            .and_then(bwindow::NativeContentHandle::web_canvas)
            .ok_or_else(|| Error("WebGL requires a canvas".into()))?;
        let size = Rc::new(Cell::new(attachment.web_size()));
        let current = Self::new(canvas, size.clone())?;
        attachment.on_resize(move |w, h| size.set((w, h)));
        Ok(current)
    }
    pub(super) fn size(&self) -> (u32, u32) {
        self.size.get()
    }
    pub(super) fn extent(&self) -> (i32, i32) {
        (self.canvas.width() as i32, self.canvas.height() as i32)
    }
    pub(super) fn resize(&self, w: u32, h: u32) -> Result<()> {
        self.canvas.set_width(w);
        self.canvas.set_height(h);
        self.make_current()
    }
    pub(super) fn ready(&self) -> std::result::Result<(), CurrentSurfaceTexture> {
        self.make_current().map_err(|_| CurrentSurfaceTexture::Lost)
    }
    pub(super) fn swap(&self) -> Result<()> {
        self.make_current()
    }
}

pub(super) struct Context(WebGl2RenderingContext);

impl std::ops::Deref for Context {
    type Target = WebGl2RenderingContext;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Context {
    pub(super) fn max_texture_size(&self) -> i32 {
        self.get_parameter(gl::MAX_TEXTURE_SIZE)
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or_default() as i32
    }
    pub(super) fn get_shader_compile_status(&self, shader: &gl::Shader) -> bool {
        self.get_shader_parameter(shader, WebGl2RenderingContext::COMPILE_STATUS)
            .is_truthy()
    }
    pub(super) fn get_program_link_status(&self, program: &gl::Program) -> bool {
        self.get_program_parameter(program, WebGl2RenderingContext::LINK_STATUS)
            .is_truthy()
    }
    pub(super) fn allocate(
        &self,
        target: u32,
        levels: i32,
        internal: u32,
        w: i32,
        h: i32,
        layers: i32,
    ) {
        if layers > 1 {
            self.tex_storage_3d(target, levels, internal, w, h, layers);
        } else {
            self.tex_storage_2d(target, levels, internal, w, h);
        }
    }

    pub(super) fn upload_words(&self, x: i32, y: i32, w: i32, h: i32, data: &[u8]) -> Result<()> {
        // WebGL requires a Uint32Array for R32UI storage textures. The view
        // is consumed synchronously, before any Wasm allocation.
        let (prefix, words, suffix) = unsafe { data.align_to::<u32>() };
        let pixels = if prefix.is_empty() && suffix.is_empty() {
            unsafe { js_sys::Uint32Array::view(words) }
        } else {
            js_sys::Uint32Array::new(&js_sys::Uint8Array::from(data).buffer())
        };
        self.tex_sub_image_2d_with_i32_and_i32_and_u32_and_type_and_opt_array_buffer_view(
            gl::TEXTURE_2D,
            0,
            x,
            y,
            w,
            h,
            gl::RED_INTEGER,
            gl::UNSIGNED_INT,
            Some(&pixels),
        )
        .map_err(|_| Error("WebGL2 storage upload failed".into()))
    }
    pub(super) fn upload_pixels(
        &self,
        target: u32,
        level: i32,
        origin: Origin3d,
        size: Extent3d,
        format: u32,
        data: &[u8],
    ) -> Result<()> {
        let (x, y, z) = (origin.x as i32, origin.y as i32, origin.z as i32);
        let (w, h, layers) = (
            size.width as i32,
            size.height as i32,
            size.depth_or_array_layers as i32,
        );
        if target == gl::TEXTURE_2D {
            self.tex_sub_image_2d_with_i32_and_i32_and_u32_and_type_and_opt_u8_array(
                target,
                level,
                x,
                y,
                w,
                h,
                format,
                gl::UNSIGNED_BYTE,
                Some(data),
            )
        } else {
            self.tex_sub_image_3d_with_opt_u8_array(
                target,
                level,
                x,
                y,
                z,
                w,
                h,
                layers,
                format,
                gl::UNSIGNED_BYTE,
                Some(data),
            )
        }
        .map_err(|_| Error("WebGL2 texture upload failed".into()))
    }
    #[cfg(feature = "image")]
    pub(super) fn read_rgba(&self, w: i32, h: i32, bytes: &mut [u8]) -> Result<()> {
        self.read_pixels_with_opt_u8_array(0, 0, w, h, gl::RGBA, gl::UNSIGNED_BYTE, Some(bytes))
            .map_err(|_| Error("WebGL2 readback failed".into()))
    }
}
