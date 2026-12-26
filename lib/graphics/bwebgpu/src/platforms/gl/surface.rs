/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::RefCell;

use super::*;

pub(crate) struct Surface {
    driver: Rc<Driver>,
    color: RefCell<Option<Texture>>,
    encode: RefCell<Option<Program>>,
}

impl Surface {
    pub(crate) fn new(attachment: &bwindow::WindowAttachment) -> Result<Self> {
        Ok(Self {
            driver: Driver::new(native::Current::window(attachment)?)?,
            color: RefCell::new(None),
            encode: RefCell::new(None),
        })
    }
    pub(crate) fn size(&self) -> (u32, u32) {
        self.driver.native.size()
    }
}

impl Context {
    pub(crate) fn with_surface(surface: &Surface) -> Result<Rc<Self>> {
        Self::create(surface.driver.clone())
    }
    pub(crate) fn formats(&self, _: &Surface) -> Result<Vec<TextureFormat>> {
        Ok(vec![
            TextureFormat::Rgba8UnormSrgb,
            TextureFormat::Rgba8Unorm,
        ])
    }
    pub(crate) fn configure(&self, s: &Surface, desc: &SurfaceConfiguration) -> Result<()> {
        self.driver.native.resize(desc.width, desc.height)?;
        let texture = self.texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width: desc.width,
                height: desc.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: desc.format,
            usage: TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })?;
        // GLES blits decode an sRGB attachment, but the default canvas
        // expects encoded RGB. Desktop GL can turn conversion off instead.
        if gl::EMBEDDED && desc.format.is_srgb() {
            if s.encode.borrow().is_none() {
                *s.encode.borrow_mut() = Some(self.program(VERTEX, ENCODE_SRGB)?);
            }
        } else {
            s.encode.borrow_mut().take();
        }
        *s.color.borrow_mut() = Some(texture);
        Ok(())
    }
    pub(crate) fn acquire(
        &self,
        s: &Surface,
    ) -> std::result::Result<(Texture, bool), CurrentSurfaceTexture> {
        self.driver.native.ready()?;
        let (width, height) = s.size();
        if width == 0 || height == 0 {
            return Err(CurrentSurfaceTexture::Occluded);
        }
        if (width as i32, height as i32) != self.driver.native.extent() {
            return Err(CurrentSurfaceTexture::Outdated);
        }
        let texture = s
            .color
            .borrow()
            .clone()
            .ok_or(CurrentSurfaceTexture::Outdated)?;
        Ok((texture, false))
    }
    pub(crate) fn present(&self, s: &Surface, texture: &Texture) -> Result<()> {
        if self.driver.native.ready().is_err() {
            return Ok(());
        }
        let gl = self.driver.current()?;
        self.attach(gl, texture, None)?;
        // Naga flips Y so offscreen rows and scissor coordinates have WebGPU
        // ordering. Flip once on the way to the default framebuffer.
        let (w, h) = self.driver.native.extent();
        gl.disable(gl::SCISSOR_TEST);
        gl.bind_framebuffer(gl::DRAW_FRAMEBUFFER, None);
        if let Some(program) = s.encode.borrow().as_ref() {
            gl.disable(gl::CULL_FACE);
            gl.disable(gl::BLEND);
            gl.disable(gl::DEPTH_TEST);
            gl.viewport(0, 0, w, h);
            gl.use_program(Some(&program.id));
            gl.bind_vertex_array(None);
            gl.active_texture(gl::TEXTURE0);
            gl.bind_sampler(0, None);
            gl.bind_texture(gl::TEXTURE_2D, Some(&texture.data.id));
            gl.draw_arrays(gl::TRIANGLES, 0, 3);
            gl.bind_texture(gl::TEXTURE_2D, None);
        } else {
            if !gl::EMBEDDED {
                gl.disable(gl::FRAMEBUFFER_SRGB);
            }
            gl.blit_framebuffer(0, 0, w, h, 0, h, w, 0, gl::COLOR_BUFFER_BIT, gl::NEAREST);
            if !gl::EMBEDDED {
                gl.enable(gl::FRAMEBUFFER_SRGB);
            }
        }
        self.driver.native.swap()
    }
}

const VERTEX: &str = "#version 300 es
void main() {
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}";

const ENCODE_SRGB: &str = "#version 300 es
precision highp float;
uniform highp sampler2D frame;
out vec4 color;
void main() {
    ivec2 p = ivec2(gl_FragCoord.xy);
    p.y = textureSize(frame, 0).y - 1 - p.y;
    vec3 rgb = texelFetch(frame, p, 0).rgb;
    vec3 high = 1.055 * pow(rgb, vec3(1.0 / 2.4)) - 0.055;
    color = vec4(mix(high, rgb * 12.92, lessThanEqual(rgb, vec3(0.0031308))), 1.0);
}";
