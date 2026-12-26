/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! One GL 3.3 core / GLES 3.0 / WebGL2 renderer.
#[cfg(any(target_family = "wasm", target_os = "android"))]
use std::cell::RefCell;
use std::rc::Rc;

use headers as gl;

use crate::*;

mod headers;

/// Storage buffers are R32UI textures of this many words per row. The
/// shader builder reads them back with the same width.
const STORAGE_ROW_WORDS: i32 = 2048;

#[cfg(not(target_family = "wasm"))]
#[path = "egl.rs"]
mod native;
#[cfg(target_family = "wasm")]
#[path = "web.rs"]
mod native;
#[cfg(feature = "window")]
mod surface;
#[cfg(feature = "window")]
pub(crate) use surface::Surface;

struct Driver {
    native: native::Current,
    gl: gl::Context,
}
impl Driver {
    fn new(native: native::Current) -> Result<Rc<Self>> {
        let gl = native.load()?;
        Ok(Rc::new(Self { native, gl }))
    }
    fn current(&self) -> Result<&gl::Context> {
        self.native.make_current()?;
        Ok(&self.gl)
    }
}

// Resources retain the context, even when dropped after their device.
macro_rules! object {
    ($name:ident,$ty:ident,$delete:ident) => {
        pub(crate) struct $name {
            driver: Rc<Driver>,
            id: gl::$ty,
        }
        impl Drop for $name {
            fn drop(&mut self) {
                if let Ok(gl) = self.driver.current() {
                    gl.$delete(Some(&self.id))
                }
            }
        }
    };
}
object!(Storage, Texture, delete_texture);
object!(Array, VertexArray, delete_vertex_array);
object!(Framebuffer, Framebuffer, delete_framebuffer);
object!(Data, Buffer, delete_buffer);
object!(Sampler, Sampler, delete_sampler);

/// Draws bind the resources of their group directly.
pub(crate) struct BindGroup;
object!(Program, Program, delete_program);
object!(Shader, Shader, delete_shader);

pub(crate) struct Context {
    driver: Rc<Driver>,
    fbo: Framebuffer,
    #[cfg(any(target_family = "wasm", target_os = "android"))]
    scratch: Data,
}
pub(crate) struct Buffer {
    data: Data,
    storage: Option<Storage>,
    // WebGL2 and GLES 3.0 lack core base-vertex draws.
    #[cfg(any(target_family = "wasm", target_os = "android"))]
    indices: Option<RefCell<Vec<u8>>>,
}
#[derive(Clone)]
pub(crate) struct Texture {
    data: Rc<Storage>,
    target: u32,
    // Whether the texture holds BGRA rows and samples them with red and blue swapped.
    #[cfg(target_os = "android")]
    swizzled: bool,
}
pub(crate) struct Pipeline {
    program: Program,
    vao: Array,
    attributes: Vec<VertexAttribute>,
    first_instance: Option<gl::UniformLocation>,
    cull: bool,
    depth: Option<DepthStencilState>,
    blend: Option<BlendState>,
}

impl Context {
    pub(super) fn new() -> Result<Rc<Self>> {
        Self::create(Driver::new(native::Current::headless()?)?)
    }
    fn create(driver: Rc<Driver>) -> Result<Rc<Self>> {
        let gl = driver.current()?;
        gl.front_face(gl::CW);
        gl.disable(gl::DITHER);
        if !gl::EMBEDDED {
            gl.enable(gl::FRAMEBUFFER_SRGB);
        }
        let fbo = Framebuffer {
            driver: driver.clone(),
            id: gl
                .create_framebuffer()
                .ok_or_else(|| Error("GL could not create framebuffer".into()))?,
        };
        #[cfg(any(target_family = "wasm", target_os = "android"))]
        let scratch = Data {
            driver: driver.clone(),
            id: gl
                .create_buffer()
                .ok_or_else(|| Error("GL could not create buffer".into()))?,
        };
        Ok(Rc::new(Self {
            driver,
            fbo,
            #[cfg(any(target_family = "wasm", target_os = "android"))]
            scratch,
        }))
    }

    pub(super) fn buffer(&self, size: u64, usage: BufferUsages) -> Result<Buffer> {
        let gl = self.driver.current()?;
        let size = i32::try_from(size).map_err(|_| Error("GL buffer too large".into()))?;
        let data = Data {
            driver: self.driver.clone(),
            id: gl
                .create_buffer()
                .ok_or_else(|| Error("GL could not create buffer".into()))?,
        };
        let target = if usage.contains(BufferUsages::INDEX) {
            gl::ELEMENT_ARRAY_BUFFER
        } else {
            gl::ARRAY_BUFFER
        };
        gl.bind_vertex_array(None);
        gl.bind_buffer(target, Some(&data.id));
        let storage = if usage.contains(BufferUsages::STORAGE) {
            let rows = (size as u32).div_ceil(STORAGE_ROW_WORDS as u32 * 4).max(1) as i32;
            if rows > gl.max_texture_size() {
                return Err(Error("GL storage texture too large".into()));
            }
            Some(self.allocate(gl::R32UI, STORAGE_ROW_WORDS, rows, 1, 1)?)
        } else {
            None
        };
        if usage.intersects(BufferUsages::INDEX | BufferUsages::UNIFORM | BufferUsages::VERTEX) {
            let size = if usage.contains(BufferUsages::UNIFORM) {
                (size + 15) & !15
            } else {
                size
            };
            gl.buffer_data_with_i32(target, size, gl::DYNAMIC_DRAW);
        }
        Ok(Buffer {
            data,
            storage,
            #[cfg(any(target_family = "wasm", target_os = "android"))]
            indices: usage
                .contains(BufferUsages::INDEX)
                .then(|| RefCell::new(vec![0; size as usize])),
        })
    }

    fn allocate(&self, internal: u32, w: i32, h: i32, layers: i32, levels: i32) -> Result<Storage> {
        let gl = self.driver.current()?;
        let target = if layers > 1 {
            gl::TEXTURE_2D_ARRAY
        } else {
            gl::TEXTURE_2D
        };
        let storage = Storage {
            driver: self.driver.clone(),
            id: gl
                .create_texture()
                .ok_or_else(|| Error("GL could not create texture".into()))?,
        };
        gl.bind_texture(target, Some(&storage.id));
        gl.tex_parameteri(target, gl::TEXTURE_MAX_LEVEL, levels - 1);
        gl.tex_parameteri(target, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
        gl.tex_parameteri(target, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
        gl.allocate(target, levels, internal, w, h, layers);
        gl.bind_texture(target, None);
        Ok(storage)
    }

    pub(super) fn texture(&self, desc: &TextureDescriptor<'_>) -> Result<Texture> {
        let format = match desc.format {
            TextureFormat::Depth32Float => gl::DEPTH_COMPONENT32F,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Bgra8UnormSrgb => gl::SRGB8_ALPHA8,
            _ => gl::RGBA8,
        };
        let size = desc.size;
        let layers = size.depth_or_array_layers as i32;
        let data = self.allocate(
            format,
            size.width as i32,
            size.height as i32,
            layers,
            desc.mip_level_count as i32,
        )?;
        let target = if layers > 1 {
            gl::TEXTURE_2D_ARRAY
        } else {
            gl::TEXTURE_2D
        };
        // GLES has no BGRA uploads, so an RGBA texture keeps BGRA rows and swaps red and blue
        // when sampled. Drawing writes RGBA, so render attachments keep RGBA rows.
        #[cfg(target_os = "android")]
        let swizzled = matches!(
            desc.format,
            TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb
        ) && !desc.usage.contains(TextureUsages::RENDER_ATTACHMENT);
        #[cfg(target_os = "android")]
        if swizzled {
            let gl = self.driver.current()?;
            gl.bind_texture(target, Some(&data.id));
            gl.tex_parameteri(target, gl::TEXTURE_SWIZZLE_R, gl::BLUE as i32);
            gl.tex_parameteri(target, gl::TEXTURE_SWIZZLE_B, gl::RED as i32);
            gl.bind_texture(target, None);
        }
        Ok(Texture {
            data: Rc::new(data),
            target,
            #[cfg(target_os = "android")]
            swizzled,
        })
    }

    pub(super) const fn bind_group(&self, _: &[(u32, Resource)]) -> Result<BindGroup> {
        Ok(BindGroup)
    }

    pub(super) fn sampler(&self, desc: &SamplerDescriptor<'_>) -> Result<Sampler> {
        let gl = self.driver.current()?;
        let id = gl
            .create_sampler()
            .ok_or_else(|| Error("GL could not create sampler".into()))?;
        for (axis, mode) in [
            (gl::TEXTURE_WRAP_S, desc.address_mode_u),
            (gl::TEXTURE_WRAP_T, desc.address_mode_v),
            (gl::TEXTURE_WRAP_R, desc.address_mode_w),
        ] {
            gl.sampler_parameteri(
                &id,
                axis,
                if mode == AddressMode::Repeat {
                    gl::REPEAT
                } else {
                    gl::CLAMP_TO_EDGE
                } as i32,
            );
        }
        let min = match (desc.min_filter, desc.mipmap_filter) {
            (FilterMode::Nearest, FilterMode::Nearest) => gl::NEAREST_MIPMAP_NEAREST,
            (FilterMode::Linear, FilterMode::Nearest) => gl::LINEAR_MIPMAP_NEAREST,
            (FilterMode::Nearest, FilterMode::Linear) => gl::NEAREST_MIPMAP_LINEAR,
            (FilterMode::Linear, FilterMode::Linear) => gl::LINEAR_MIPMAP_LINEAR,
        };
        gl.sampler_parameteri(&id, gl::TEXTURE_MIN_FILTER, min as i32);
        gl.sampler_parameteri(
            &id,
            gl::TEXTURE_MAG_FILTER,
            if desc.mag_filter == FilterMode::Linear {
                gl::LINEAR
            } else {
                gl::NEAREST
            } as i32,
        );
        gl.sampler_parameterf(&id, gl::TEXTURE_MIN_LOD, desc.lod_min_clamp);
        gl.sampler_parameterf(&id, gl::TEXTURE_MAX_LOD, desc.lod_max_clamp);
        Ok(Sampler {
            driver: self.driver.clone(),
            id,
        })
    }

    fn program(&self, vertex: &str, fragment: &str) -> Result<Program> {
        let gl = self.driver.current()?;

        let program = Program {
            driver: self.driver.clone(),
            id: gl
                .create_program()
                .ok_or_else(|| Error("GL could not create program".into()))?,
        };
        let id = &program.id;
        for (stage, source) in [(gl::VERTEX_SHADER, vertex), (gl::FRAGMENT_SHADER, fragment)] {
            let shader = Shader {
                driver: self.driver.clone(),
                id: gl
                    .create_shader(stage)
                    .ok_or_else(|| Error("GL could not create shader".into()))?,
            };
            gl.shader_source(&shader.id, source);
            gl.compile_shader(&shader.id);
            if !gl.get_shader_compile_status(&shader.id) {
                return Err(Error(format!(
                    "GL shader: {}",
                    gl.get_shader_info_log(&shader.id).unwrap_or_default()
                )));
            }
            gl.attach_shader(id, &shader.id);
        }
        gl.link_program(id);
        if !gl.get_program_link_status(id) {
            return Err(Error(format!(
                "GL program: {}",
                gl.get_program_info_log(id).unwrap_or_default()
            )));
        }
        Ok(program)
    }

    fn source<'a>(module: &'a ShaderModule, name: Option<&str>) -> Result<&'a str> {
        let NativeSource::Glsl(sources) = &module.source else {
            return Err(Error("GL requires build-time GLSL".into()));
        };
        let entry = module.entry(name);
        sources
            .iter()
            .find(|(key, _)| key == entry)
            .map(|(_, source)| source.as_str())
            .ok_or_else(|| Error(format!("Missing GLSL entry {entry}")))
    }

    pub(super) fn pipeline(&self, desc: &RenderPipelineDescriptor<'_>) -> Result<Pipeline> {
        let gl = self.driver.current()?;
        let fs = desc.fragment.as_ref().expect("fragment validated");
        let program = self.program(
            Self::source(desc.vertex.module, desc.vertex.entry_point)?,
            Self::source(fs.module, fs.entry_point)?,
        )?;
        let id = &program.id;
        gl.use_program(Some(id));
        if let Some(location) = gl.get_uniform_location(id, "bwebgpu_storage") {
            gl.uniform1i(Some(&location), 1);
        }
        let first_instance = gl.get_uniform_location(id, "naga_vs_first_instance");
        let vao = Array {
            driver: self.driver.clone(),
            id: gl
                .create_vertex_array()
                .ok_or_else(|| Error("GL could not create vertex array".into()))?,
        };
        let attributes = desc
            .vertex
            .buffers
            .first()
            .and_then(Option::as_ref)
            .map(|layout| layout.attributes.to_vec())
            .unwrap_or_default();
        Ok(Pipeline {
            program,
            vao,
            attributes,
            first_instance,
            cull: desc.primitive.cull_mode.is_some(),
            depth: desc.depth_stencil,
            blend: fs.targets[0].expect("color validated").blend,
        })
    }

    /// GL orders the write before later draws, so it runs now from the caller's data.
    pub(super) fn write_buffer(
        &self,
        buffer: &crate::Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<()> {
        let gl = self.driver.current()?;
        let native = buffer.inner.native.fallback();
        let usage = buffer.inner.usage;
        if let Some(storage) = &native.storage {
            gl.active_texture(gl::TEXTURE0);
            gl.bind_texture(gl::TEXTURE_2D, Some(&storage.id));
            let mut word = offset as i32 / 4;
            let mut bytes = data;
            while !bytes.is_empty() {
                let x = word % STORAGE_ROW_WORDS;
                let words = bytes.len() as i32 / 4;
                let width = (STORAGE_ROW_WORDS - x).min(words);
                let rows = if x == 0 {
                    (words / STORAGE_ROW_WORDS).max(1)
                } else {
                    1
                };
                let (chunk, rest) = bytes.split_at((width * rows * 4) as usize);
                gl.upload_words(x, word / STORAGE_ROW_WORDS, width, rows, chunk)?;
                bytes = rest;
                word += width * rows;
            }
        }
        if usage.intersects(BufferUsages::VERTEX | BufferUsages::UNIFORM | BufferUsages::INDEX) {
            let target = if usage.contains(BufferUsages::INDEX) {
                // Index bindings belong to the bound vertex array.
                gl.bind_vertex_array(None);
                gl::ELEMENT_ARRAY_BUFFER
            } else {
                gl::ARRAY_BUFFER
            };
            gl.bind_buffer(target, Some(&native.data.id));
            gl.buffer_sub_data_with_i32_and_u8_array(target, offset as i32, data);
            #[cfg(any(target_family = "wasm", target_os = "android"))]
            if let Some(indices) = &native.indices {
                let start = offset as usize;
                indices.borrow_mut()[start..start + data.len()].copy_from_slice(data);
            }
        }
        Ok(())
    }

    pub(super) fn write_texture(
        &self,
        texture: &crate::Texture,
        mip: u32,
        origin: Origin3d,
        rows: &TexelRows<'_>,
    ) -> Result<()> {
        let gl = self.driver.current()?;
        let native = texture.inner.native.fallback();
        let bgra = matches!(
            texture.inner.format,
            TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb
        );
        // Desktop GL uploads BGRA rows as they are, GLES into a swizzled texture.
        // WebGL2 and GLES render attachments only take RGBA rows.
        #[cfg(not(any(target_family = "wasm", target_os = "android")))]
        let (format, swap) = (if bgra { gl::BGRA } else { gl::RGBA }, false);
        #[cfg(target_family = "wasm")]
        let (format, swap) = (gl::RGBA, bgra);
        #[cfg(target_os = "android")]
        let (format, swap) = (gl::RGBA, bgra && !native.swizzled);
        let size = rows.size;
        // GL reads packed rows, so only padded or swapped rows are copied.
        let packed;
        let data = if rows.is_packed() && !swap {
            rows.data
        } else {
            let image = rows.row * size.height as usize;
            let mut data = vec![0; image * size.depth_or_array_layers as usize];
            rows.copy_to(&mut data, rows.row, image);
            if swap {
                // Swapping red and blue in a word vectorizes, swapping bytes in place does not.
                for pixel in data.as_chunks_mut::<4>().0 {
                    let value = u32::from_le_bytes(*pixel);
                    *pixel = (value & 0xff00_ff00 | (value >> 16) & 0xff | (value & 0xff) << 16)
                        .to_le_bytes();
                }
            }
            packed = data;
            &packed
        };
        gl.active_texture(gl::TEXTURE0);
        gl.bind_texture(native.target, Some(&native.data.id));
        gl.upload_pixels(native.target, mip as i32, origin, size, format, data)
    }

    fn attach(&self, gl: &gl::Context, color: &Texture, depth: Option<&Texture>) -> Result<()> {
        gl.bind_framebuffer(gl::FRAMEBUFFER, Some(&self.fbo.id));
        gl.framebuffer_texture_2d(
            gl::FRAMEBUFFER,
            gl::COLOR_ATTACHMENT0,
            gl::TEXTURE_2D,
            Some(&color.data.id),
            0,
        );
        gl.framebuffer_texture_2d(
            gl::FRAMEBUFFER,
            gl::DEPTH_ATTACHMENT,
            gl::TEXTURE_2D,
            depth.map(|t| &t.data.id),
            0,
        );
        if gl.check_framebuffer_status(gl::FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
            return Err(Error("Incomplete GL framebuffer".into()));
        }
        Ok(())
    }

    pub(super) fn submit(&self, passes: Vec<Pass>) -> Result<()> {
        let gl = self.driver.current()?;
        gl.bind_vertex_array(None);
        gl.active_texture(gl::TEXTURE0);
        for pass in passes {
            self.attach(
                gl,
                pass.color.texture.inner.native.fallback(),
                pass.depth
                    .as_ref()
                    .map(|view| view.texture.inner.native.fallback()),
            )?;
            gl.disable(gl::SCISSOR_TEST);
            if let Some(color) = pass.clear {
                gl.clear_color(
                    color.r as f32,
                    color.g as f32,
                    color.b as f32,
                    color.a as f32,
                );
                gl.clear(gl::COLOR_BUFFER_BIT);
            }
            if let Some(depth) = pass.clear_depth {
                gl.depth_mask(true);
                gl.clear_depth(depth);
                gl.clear(gl::DEPTH_BUFFER_BIT);
            }
            gl.enable(gl::SCISSOR_TEST);
            let mut previous = None;
            for draw in &pass.draws {
                let first_instance =
                    previous.is_none_or(|p: &Draw| p.instances.start != draw.instances.start);
                let mut changes = draw.changes(previous.replace(draw));
                // Vertex attributes and the index buffer belong to the vertex array of a pipeline,
                // and instanced attributes start at the first instance.
                changes.vertex |= changes.pipeline || first_instance;
                self.draw(gl, draw, changes)?;
            }
        }
        Ok(())
    }

    fn draw(&self, gl: &gl::Context, draw: &Draw, changes: Changes) -> Result<()> {
        let pipeline = draw.pipeline.native.fallback();
        if changes.pipeline {
            gl.use_program(Some(&pipeline.program.id));
            gl.bind_vertex_array(Some(&pipeline.vao.id));
        }
        if let Some(location) = &pipeline.first_instance {
            gl.uniform1ui(Some(location), draw.instances.start);
        }
        if changes.pipeline {
            Self::pipeline_state(gl, pipeline);
        }
        if changes.group {
            Self::bind_resources(gl, draw);
        }
        if changes.vertex {
            Self::vertex(gl, draw, pipeline);
        }
        if changes.viewport {
            let [x, y, w, h, near, far] = draw.viewport;
            gl.viewport(x as i32, y as i32, w as i32, h as i32);
            gl.depth_range(near, far);
        }
        if changes.scissor {
            let [x, y, w, h] = draw.scissor;
            gl.scissor(x as i32, y as i32, w as i32, h as i32);
        }
        self.issue(gl, draw)
    }

    fn pipeline_state(gl: &gl::Context, pipeline: &Pipeline) {
        if pipeline.cull {
            gl.enable(gl::CULL_FACE);
        } else {
            gl.disable(gl::CULL_FACE);
        }
        if let Some(depth) = pipeline.depth {
            gl.enable(gl::DEPTH_TEST);
            gl.depth_mask(depth.depth_write_enabled.unwrap_or(false));
            gl.depth_func(
                gl::NEVER + depth.depth_compare.unwrap_or(CompareFunction::LessEqual) as u32 - 1,
            );
        } else {
            gl.disable(gl::DEPTH_TEST);
        }
        if let Some(blend) = pipeline.blend {
            gl.enable(gl::BLEND);
            gl.blend_equation_separate(
                operation(blend.color.operation),
                operation(blend.alpha.operation),
            );
            gl.blend_func_separate(
                factor(blend.color.src_factor),
                factor(blend.color.dst_factor),
                factor(blend.alpha.src_factor.for_alpha()),
                factor(blend.alpha.dst_factor.for_alpha()),
            );
        } else {
            gl.disable(gl::BLEND);
        }
    }

    fn bind_resources(gl: &gl::Context, draw: &Draw) {
        for (_, resource) in draw.group.iter().flat_map(|group| group.entries.iter()) {
            match resource {
                Resource::Buffer(buffer) => {
                    let native = buffer.inner.native.fallback();
                    if buffer.inner.usage.contains(BufferUsages::UNIFORM) {
                        gl.bind_buffer_base(gl::UNIFORM_BUFFER, 0, Some(&native.data.id));
                    }
                    if let Some(storage) = &native.storage {
                        gl.active_texture(gl::TEXTURE1);
                        gl.bind_texture(gl::TEXTURE_2D, Some(&storage.id));
                        gl.active_texture(gl::TEXTURE0);
                    }
                }
                Resource::Texture(view) => {
                    let texture = view.texture.inner.native.fallback();
                    gl.bind_texture(texture.target, Some(&texture.data.id));
                }
                Resource::Sampler(sampler) => {
                    gl.bind_sampler(0, Some(&sampler.native.fallback().id))
                }
            }
        }
    }

    fn vertex(gl: &gl::Context, draw: &Draw, pipeline: &Pipeline) {
        if let Some(layout) = draw.pipeline.vertex {
            let (buffer, range) = draw.vertex.as_ref().expect("validated vertex buffer");
            gl.bind_buffer(
                gl::ARRAY_BUFFER,
                Some(&buffer.inner.native.fallback().data.id),
            );
            let instanced = layout.step_mode == VertexStepMode::Instance;
            let start = range.start
                + if instanced {
                    u64::from(draw.instances.start) * layout.stride
                } else {
                    0
                };
            for attr in &pipeline.attributes {
                let (count, kind) = match attr.format {
                    VertexFormat::Float32x2 => (2, gl::FLOAT),
                    VertexFormat::Float32x3 => (3, gl::FLOAT),
                    VertexFormat::Float32x4 => (4, gl::FLOAT),
                    VertexFormat::Uint32x2 => (2, gl::UNSIGNED_INT),
                    VertexFormat::Uint32x3 => (3, gl::UNSIGNED_INT),
                    VertexFormat::Uint8x4 | VertexFormat::Unorm8x4 => (4, gl::UNSIGNED_BYTE),
                    VertexFormat::Sint16x4 => (4, gl::SHORT),
                };
                let index = attr.shader_location;
                gl.enable_vertex_attrib_array(index);
                gl.vertex_attrib_divisor(index, u32::from(instanced));
                let offset = (start + attr.offset) as i32;
                if kind == gl::FLOAT || attr.format == VertexFormat::Unorm8x4 {
                    gl.vertex_attrib_pointer_with_i32(
                        index,
                        count,
                        kind,
                        kind != gl::FLOAT,
                        layout.stride as i32,
                        offset,
                    );
                } else {
                    gl.vertex_attrib_i_pointer_with_i32(
                        index,
                        count,
                        kind,
                        layout.stride as i32,
                        offset,
                    );
                }
            }
        }
    }

    fn issue(&self, gl: &gl::Context, draw: &Draw) -> Result<()> {
        let instances = draw.instances.len() as i32;
        match &draw.kind {
            DrawKind::Direct(range) => gl.draw_arrays_instanced(
                gl::TRIANGLES,
                range.start as i32,
                range.len() as i32,
                instances,
            ),
            DrawKind::Indexed {
                indices,
                base_vertex,
                binding,
            } => {
                let buffer = binding.buffer.inner.native.fallback();
                let bytes = binding.format.byte_size();
                let offset = (binding.range.start + u64::from(indices.start) * bytes) as i32;
                let kind = if bytes == 2 {
                    gl::UNSIGNED_SHORT
                } else {
                    gl::UNSIGNED_INT
                };
                let count = indices.len() as i32;
                gl.bind_buffer(gl::ELEMENT_ARRAY_BUFFER, Some(&buffer.data.id));
                if *base_vertex == 0 {
                    gl.draw_elements_instanced_with_i32(
                        gl::TRIANGLES,
                        count,
                        kind,
                        offset,
                        instances,
                    );
                } else {
                    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
                    gl.draw_elements_instanced_base_vertex(
                        gl::TRIANGLES,
                        count,
                        kind,
                        offset,
                        instances,
                        *base_vertex,
                    );
                    #[cfg(any(target_family = "wasm", target_os = "android"))]
                    {
                        #[cfg(target_family = "wasm")]
                        if self.driver.native.base_vertex(
                            count,
                            kind,
                            offset,
                            instances,
                            *base_vertex,
                        ) {
                            return Ok(());
                        }
                        let data = buffer.indices.as_ref().expect("index buffer").borrow();
                        let start = offset as usize;
                        let end = start + indices.len() * bytes as usize;
                        // One loop per index width, with overflow checked after it, vectorizes.
                        let mut adjusted = vec![0; indices.len() * 4];
                        let mut overflow = false;
                        let mut rebase = |output: &mut [u8; 4], index: u32| {
                            let (value, overflowed) = index.overflowing_add_signed(*base_vertex);
                            overflow |= overflowed;
                            *output = value.to_le_bytes();
                        };
                        let outputs = adjusted.as_chunks_mut::<4>().0.iter_mut();
                        if bytes == 2 {
                            for (output, index) in outputs.zip(data[start..end].as_chunks().0) {
                                rebase(output, u32::from(u16::from_le_bytes(*index)));
                            }
                        } else {
                            for (output, index) in outputs.zip(data[start..end].as_chunks().0) {
                                rebase(output, u32::from_le_bytes(*index));
                            }
                        }
                        if overflow {
                            return Err(Error("GL base vertex out of range".into()));
                        }
                        gl.bind_buffer(gl::ELEMENT_ARRAY_BUFFER, Some(&self.scratch.id));
                        gl.buffer_data_with_u8_array(
                            gl::ELEMENT_ARRAY_BUFFER,
                            &adjusted,
                            gl::STREAM_DRAW,
                        );
                        gl.draw_elements_instanced_with_i32(
                            gl::TRIANGLES,
                            count,
                            gl::UNSIGNED_INT,
                            0,
                            instances,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "image")]
    pub(super) fn read_texture(
        &self,
        texture: &Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        let gl = self.driver.current()?;
        self.attach(gl, texture, None)?;
        let mut bytes = vec![0; width as usize * height as usize * 4];
        gl.read_rgba(width as i32, height as i32, &mut bytes)?;
        Ok(bytes)
    }
}

const fn operation(op: BlendOperation) -> u32 {
    match op {
        BlendOperation::Add => gl::FUNC_ADD,
        BlendOperation::Subtract => gl::FUNC_SUBTRACT,
        BlendOperation::ReverseSubtract => gl::FUNC_REVERSE_SUBTRACT,
        BlendOperation::Min => gl::MIN,
        BlendOperation::Max => gl::MAX,
    }
}
const fn factor(value: BlendFactor) -> u32 {
    match value {
        BlendFactor::Zero => gl::ZERO,
        BlendFactor::One => gl::ONE,
        BlendFactor::Src => gl::SRC_COLOR,
        BlendFactor::OneMinusSrc => gl::ONE_MINUS_SRC_COLOR,
        BlendFactor::SrcAlpha => gl::SRC_ALPHA,
        BlendFactor::OneMinusSrcAlpha => gl::ONE_MINUS_SRC_ALPHA,
        BlendFactor::Dst => gl::DST_COLOR,
        BlendFactor::OneMinusDst => gl::ONE_MINUS_DST_COLOR,
        BlendFactor::DstAlpha => gl::DST_ALPHA,
        BlendFactor::OneMinusDstAlpha => gl::ONE_MINUS_DST_ALPHA,
        BlendFactor::SrcAlphaSaturated => gl::SRC_ALPHA_SATURATE,
    }
}
