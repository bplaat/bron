/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Wii U's GX2 with two small hand written shaders in place of a fixed function pipeline:
//! the CPU transforms and lights the vertices in linear light like the vertex lighting of the
//! other backends and streams them in world space, the GPU projects and textures them and adds
//! the fog per pixel. Each frame is drawn once and scaled to both the TV and the GamePad.

#![allow(unsafe_code)]

use std::mem::{MaybeUninit, offset_of};
use std::ops::Range;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::LazyLock;

use wut_sys::*;

use super::{
    Backend, Blend, Environment, Light, MAX_LIGHTS, MaterialState, Rect, TextureData, Vertex,
};
use crate::math::{Color, Mat4, Vec3, vec3};

#[repr(C, align(64))]
struct Shader<T: ?Sized>(T);

static SHADER: &Shader<[u8]> = &Shader(*include_bytes!(concat!(env!("OUT_DIR"), "/shader.gsh")));

/// The most vertices the draws of one frame stream.
const STREAM_VERTICES: usize = 512 * 1024;

/// The linear values of the sRGB bytes.
static LINEAR: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|value| Color::rgb(value as u8, 0, 0).to_linear()[0]));

fn linear(color: Color) -> [f32; 4] {
    let channel = |c: u8| LINEAR[usize::from(c)];
    [
        channel(color.r),
        channel(color.g),
        channel(color.b),
        f32::from(color.a) / 255.0,
    ]
}

/// A vertex of the shaders: lit and in world space.
#[repr(C)]
#[derive(Clone, Copy)]
struct GpuVertex {
    position: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
}

/// Memory the GPU reads, freed when dropped.
struct GpuMemory<T> {
    pointer: NonNull<T>,
    length: usize,
}

impl<T: Copy> GpuMemory<T> {
    fn new(alignment: usize, length: usize) -> Self {
        // SAFETY: memalign only allocates, a null pointer is caught below.
        let pointer = unsafe { memalign(alignment, length.max(1) * size_of::<T>()) };
        let pointer = NonNull::new(pointer.cast::<T>()).expect("Out of GPU memory");
        Self { pointer, length }
    }

    const fn slice(&mut self) -> &mut [T] {
        // SAFETY: The pointer holds length values of T, which are plain data the GPU reads.
        unsafe { std::slice::from_raw_parts_mut(self.pointer.as_ptr(), self.length) }
    }

    /// Writes a part back from the CPU cache and drops it from the GPU caches.
    fn invalidate(&mut self, range: Range<usize>, mode: u32) {
        let part = &mut self.slice()[range];
        // SAFETY: The part is memory of this allocation.
        unsafe { GX2Invalidate(mode, part.as_mut_ptr().cast(), size_of_val(part) as u32) };
    }
}

impl<T> Drop for GpuMemory<T> {
    fn drop(&mut self) {
        // SAFETY: The pointer came from memalign and is freed once.
        unsafe { free(self.pointer.as_ptr().cast()) }
    }
}

pub(crate) struct Mesh {
    vertices: Vec<Vertex>,
    /// The linear vertex colors.
    colors: Vec<[f32; 4]>,
    indices: GpuMemory<u32>,
}

struct TextureInner {
    texture: GX2Texture,
    sampler: usize,
    _image: GpuMemory<u8>,
}

#[derive(Clone)]
pub(crate) struct Texture(Rc<TextureInner>);

/// A light in linear light.
enum LinearLight {
    Directional {
        towards: Vec3,
        color: Vec3,
    },
    Point {
        position: Vec3,
        color: Vec3,
        range: f32,
    },
}

fn linear_rgb(color: Color, intensity: f32) -> Vec3 {
    let [r, g, b, _] = color.to_linear();
    vec3(r, g, b) * intensity
}

/// The offsets of the uniform registers.
struct Uniforms {
    view_projection: u32,
    uv_transform: u32,
    camera: u32,
    fog_color: u32,
    fog_params: u32,
}

const fn flag(value: bool) -> BOOL {
    if value { TRUE } else { FALSE }
}

pub(crate) struct Gx2 {
    group: WHBGfxShaderGroup,
    uniforms: Uniforms,
    /// Clamped and repeating, each sharp and smooth.
    samplers: [GX2Sampler; 4],
    white: Texture,
    stream: GpuMemory<GpuVertex>,
    used: usize,
    size: (u32, u32),
    fog: Option<super::Fog>,
    ambient: Vec3,
    lights: Vec<LinearLight>,
    state: MaterialState,
    color: [f32; 4],
}

impl Gx2 {
    pub(crate) fn new() -> Option<Self> {
        // SAFETY: The GPU is started once before it is used, the shader binary is aligned and lives forever.
        unsafe {
            if WHBGfxInit() == FALSE {
                return None;
            }
            let mut group = MaybeUninit::<WHBGfxShaderGroup>::zeroed().assume_init();
            if WHBGfxLoadGFDShaderGroup(&mut group, 0, SHADER.0.as_ptr().cast()) == FALSE {
                return None;
            }
            for (name, offset, format) in [
                (
                    c"aPosition",
                    offset_of!(GpuVertex, position),
                    GX2_ATTRIB_FORMAT_FLOAT_32_32_32,
                ),
                (
                    c"aTexCoord",
                    offset_of!(GpuVertex, uv),
                    GX2_ATTRIB_FORMAT_FLOAT_32_32,
                ),
                (
                    c"aColor",
                    offset_of!(GpuVertex, color),
                    GX2_ATTRIB_FORMAT_FLOAT_32_32_32_32,
                ),
            ] {
                WHBGfxInitShaderAttribute(&mut group, name.as_ptr(), 0, offset as u32, format);
            }
            WHBGfxInitFetchShader(&mut group);
            let uniforms = Uniforms {
                view_projection: GX2GetVertexUniformVar(group.vertex_shader, c"uViewProjection")?
                    .offset,
                uv_transform: GX2GetVertexUniformVar(group.vertex_shader, c"uUvTransform")?.offset,
                camera: GX2GetVertexUniformVar(group.vertex_shader, c"uCamera")?.offset,
                fog_color: GX2GetPixelUniformVar(group.pixel_shader, c"uFogColor")?.offset,
                fog_params: GX2GetPixelUniformVar(group.pixel_shader, c"uFogParams")?.offset,
            };

            // The frame is drawn in linear light to an sRGB buffer
            let buffer = WHBGfxGetTVColourBuffer();
            let surface = &mut (*buffer).surface;
            surface.format = GX2_SURFACE_FORMAT_SRGB_R8_G8_B8_A8;
            let size = (surface.width, surface.height);
            GX2InitColorBufferRegs(buffer);

            let samplers = std::array::from_fn(|index| {
                let mut sampler = GX2Sampler::default();
                let clamp = if index & 2 != 0 {
                    GX2_TEX_CLAMP_MODE_WRAP
                } else {
                    GX2_TEX_CLAMP_MODE_CLAMP
                };
                let filter = if index & 1 != 0 {
                    GX2_TEX_XY_FILTER_MODE_LINEAR
                } else {
                    GX2_TEX_XY_FILTER_MODE_POINT
                };
                GX2InitSampler(&mut sampler, clamp, filter);
                sampler
            });

            let mut gx2 = Self {
                group,
                uniforms,
                samplers,
                white: Self::texture(&[255; 4 * 4 * 4], 4, 4, false, false),
                stream: GpuMemory::new(GX2_VERTEX_BUFFER_ALIGNMENT, STREAM_VERTICES),
                used: 0,
                size,
                fog: None,
                ambient: Vec3::ONE,
                lights: Vec::new(),
                state: MaterialState::default(),
                color: [1.0; 4],
            };
            gx2.environment(&Environment::default());
            Some(gx2)
        }
    }

    fn texture(pixels: &[u8], width: u32, height: u32, repeat: bool, smooth: bool) -> Texture {
        // SAFETY: The zeroed texture is valid plain data, the image is allocated with the size and alignment GX2 asks for.
        unsafe {
            let mut texture = MaybeUninit::<GX2Texture>::zeroed().assume_init();
            let surface = &mut texture.surface;
            surface.dim = GX2_SURFACE_DIM_TEXTURE_2D;
            surface.width = width;
            surface.height = height;
            surface.depth = 1;
            surface.mip_levels = 1;
            surface.format = GX2_SURFACE_FORMAT_SRGB_R8_G8_B8_A8;
            surface.r#use = GX2_SURFACE_USE_TEXTURE;
            surface.tile_mode = GX2_TILE_MODE_LINEAR_ALIGNED;
            texture.view_num_mips = 1;
            texture.view_num_slices = 1;
            texture.comp_map = GX2_COMP_MAP_RGBA;
            GX2CalcSurfaceSizeAndAlignment(&mut texture.surface);
            GX2InitTextureRegs(&mut texture);

            // The rows of a linear texture are padded to its pitch
            let surface = &mut texture.surface;
            let mut image = GpuMemory::new(surface.alignment as usize, surface.image_size as usize);
            let (pitch, row) = (surface.pitch as usize * 4, width as usize * 4);
            for (target, source) in image.slice().chunks_mut(pitch).zip(pixels.chunks(row)) {
                target[..row].copy_from_slice(source);
            }
            image.invalidate(0..image.length, GX2_INVALIDATE_MODE_CPU_TEXTURE);
            surface.image = image.pointer.as_ptr().cast();
            Texture(Rc::new(TextureInner {
                texture,
                sampler: usize::from(repeat) * 2 + usize::from(smooth),
                _image: image,
            }))
        }
    }

    /// Binds what the frame's context state doesn't keep: the sRGB target, the shaders, the
    /// stream and clipping from depth 0 like the other backends.
    fn bind(&mut self) {
        // SAFETY: The shaders and the stream live as long as the backend.
        unsafe {
            GX2SetColorBuffer(WHBGfxGetTVColourBuffer(), GX2_RENDER_TARGET_0);
            GX2SetFetchShader(&self.group.fetch_shader);
            GX2SetVertexShader(self.group.vertex_shader);
            GX2SetPixelShader(self.group.pixel_shader);
            GX2SetRasterizerClipControlEx(TRUE, TRUE, TRUE);
            GX2SetAttribBuffer(
                0,
                (self.stream.length * size_of::<GpuVertex>()) as u32,
                size_of::<GpuVertex>() as u32,
                self.stream.pointer.as_ptr().cast(),
            );
        }
        self.apply_material();
    }

    /// The light that falls on a point with a normal.
    fn light(ambient: Vec3, lights: &[LinearLight], position: Vec3, normal: Vec3) -> Vec3 {
        let mut light = ambient;
        for source in lights {
            light += match *source {
                LinearLight::Directional { towards, color } => color * normal.dot(towards).max(0.0),
                LinearLight::Point {
                    position: at,
                    color,
                    range,
                } => {
                    let to_light = at - position;
                    let distance = to_light.length();
                    let fade = (1.0 - distance / range).clamp(0.0, 1.0);
                    color * (normal.dot(to_light / distance.max(1e-4)).max(0.0) * fade * fade)
                }
            };
        }
        light
    }

    /// Transforms, lights and streams vertices, the start of them in the stream.
    fn stream(
        &mut self,
        vertices: &[Vertex],
        colors: impl Iterator<Item = [f32; 4]>,
        model: &Mat4,
    ) -> Option<u32> {
        let range = self.used..self.used + vertices.len();
        if range.end > self.stream.length {
            return None;
        }
        self.used = range.end;
        let [mr, mg, mb, ma] = self.color;
        let (lit, ambient, lights) = (self.state.lit, self.ambient, &self.lights);
        for ((target, vertex), [r, g, b, a]) in self.stream.slice()[range.clone()]
            .iter_mut()
            .zip(vertices)
            .zip(colors)
        {
            let position = model.transform_point(Vec3::from(vertex.position));
            let mut rgb = vec3(r * mr, g * mg, b * mb);
            if lit {
                let normal = model
                    .transform_vector(Vec3::from(vertex.normal))
                    .normalize();
                rgb = rgb.mul_elements(Self::light(ambient, lights, position, normal));
            }
            *target = GpuVertex {
                position: position.to_array(),
                uv: vertex.uv,
                color: [rgb.x, rgb.y, rgb.z, a * ma],
            };
        }
        self.stream
            .invalidate(range.clone(), GX2_INVALIDATE_MODE_CPU_ATTRIBUTE_BUFFER);
        Some(range.start as u32)
    }

    fn apply_material(&self) {
        let state = &self.state;
        let (blend, source, destination) = match state.blend {
            Blend::Opaque => (0, GX2_BLEND_MODE_ONE, GX2_BLEND_MODE_ZERO),
            Blend::Alpha => (1, GX2_BLEND_MODE_SRC_ALPHA, GX2_BLEND_MODE_INV_SRC_ALPHA),
            Blend::Additive => (1, GX2_BLEND_MODE_SRC_ALPHA, GX2_BLEND_MODE_ONE),
        };
        let compare = if state.depth_test {
            GX2_COMPARE_FUNC_LEQUAL
        } else {
            GX2_COMPARE_FUNC_ALWAYS
        };
        let (fog_color, fog_params) = match self.fog.filter(|_| state.fog) {
            Some(fog) => {
                let [r, g, b, _] = fog.color.to_linear();
                let scale = 1.0 / (fog.end - fog.start).max(1e-4);
                ([r, g, b, 1.0], [scale, -fog.start * scale, 1.0, 0.0])
            }
            None => ([0.0; 4], [0.0; 4]),
        };
        let uniforms = &self.uniforms;
        // SAFETY: The uniform arrays outlive the calls.
        unsafe {
            GX2SetVertexUniformReg(uniforms.uv_transform, 4, state.uv_transform.as_ptr().cast());
            GX2SetPixelUniformReg(uniforms.fog_color, 4, fog_color.as_ptr().cast());
            GX2SetPixelUniformReg(uniforms.fog_params, 4, fog_params.as_ptr().cast());
            // The depth test also turns depth writes off, so a draw without it passes always
            GX2SetDepthOnlyControl(TRUE, flag(state.depth_write), compare);
            GX2SetCullOnlyControl(GX2_FRONT_FACE_CCW, FALSE, flag(state.cull));
            GX2SetColorControl(GX2_LOGIC_OP_COPY, blend, FALSE, TRUE);
            GX2SetBlendControl(
                GX2_RENDER_TARGET_0,
                source,
                destination,
                GX2_BLEND_COMBINE_MODE_ADD,
                FALSE,
                GX2_BLEND_MODE_ONE,
                GX2_BLEND_MODE_ZERO,
                GX2_BLEND_COMBINE_MODE_ADD,
            );
            GX2SetAlphaTest(flag(state.cutout), GX2_COMPARE_FUNC_GEQUAL, 0.5);
        }
    }
}

impl Backend for Gx2 {
    type Mesh = Mesh;
    type Texture = Texture;

    fn create_mesh(&mut self, vertices: &[Vertex], indices: &[u32]) -> Mesh {
        let mut gpu_indices = GpuMemory::new(GX2_VERTEX_BUFFER_ALIGNMENT, indices.len());
        gpu_indices.slice().copy_from_slice(indices);
        gpu_indices.invalidate(0..indices.len(), GX2_INVALIDATE_MODE_CPU_ATTRIBUTE_BUFFER);
        Mesh {
            vertices: vertices.to_vec(),
            colors: vertices.iter().map(|vertex| linear(vertex.color)).collect(),
            indices: gpu_indices,
        }
    }

    fn create_texture(&mut self, texture: &TextureData) -> Texture {
        Self::texture(
            &texture.pixels,
            texture.width,
            texture.height,
            texture.repeat,
            texture.smooth,
        )
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn resize(&mut self) {}

    fn begin(&mut self) -> bool {
        self.used = 0;
        // SAFETY: libwhb is started.
        unsafe {
            WHBGfxBeginRender();
            WHBGfxBeginRenderTV();
        }
        self.bind();
        true
    }

    fn clear(&mut self, color: Color) {
        let [r, g, b, _] = color.to_linear();
        // Clearing restores the context state of the TV, which binds libwhb's own target
        // SAFETY: libwhb is started.
        unsafe { WHBGfxClearColor(r, g, b, 1.0) };
        self.bind();
    }

    fn viewport(&mut self, rect: Rect) {
        let (width, height) = (self.size.0 as f32, self.size.1 as f32);
        let x = rect.x.clamp(0.0, width - 1.0);
        let y = rect.y.clamp(0.0, height - 1.0);
        let (w, h) = (
            rect.width.min(width - x).max(1.0),
            rect.height.min(height - y).max(1.0),
        );
        // SAFETY: libwhb is started.
        unsafe {
            GX2SetViewport(x, y, w, h, 0.0, 1.0);
            GX2SetScissor(x as u32, y as u32, w as u32, h as u32);
        }
    }

    fn camera(&mut self, view: &Mat4, projection: &Mat4) {
        let view_projection = *projection * *view;
        let rows: [f32; 16] = std::array::from_fn(|i| view_projection.row(i / 4).to_array()[i % 4]);
        // SAFETY: The rows outlive the call.
        unsafe {
            GX2SetVertexUniformReg(self.uniforms.view_projection, 16, rows.as_ptr().cast());
        }
    }

    fn environment(&mut self, environment: &Environment) {
        self.fog = environment.fog;
        self.ambient = linear_rgb(environment.ambient, environment.ambient_intensity);
        self.lights = environment
            .lights
            .iter()
            .take(MAX_LIGHTS)
            .map(|light| match *light {
                Light::Directional {
                    direction,
                    color,
                    intensity,
                } => LinearLight::Directional {
                    towards: -direction.normalize(),
                    color: linear_rgb(color, intensity),
                },
                Light::Point {
                    position,
                    color,
                    intensity,
                    range,
                } => LinearLight::Point {
                    position,
                    color: linear_rgb(color, intensity),
                    range,
                },
            })
            .collect();
        let Vec3 { x, y, z } = environment.camera_position;
        let camera = [x, y, z, 1.0];
        // SAFETY: The camera outlives the call.
        unsafe { GX2SetVertexUniformReg(self.uniforms.camera, 4, camera.as_ptr().cast()) };
        self.apply_material();
    }

    fn material(&mut self, state: &MaterialState, texture: Option<&Texture>) {
        self.state = *state;
        self.color = state.color.to_linear();
        let texture = &texture.unwrap_or(&self.white).0;
        // SAFETY: The texture and sampler live until the GPU finished the frame, the renderer keeps them.
        unsafe {
            GX2SetPixelTexture(&texture.texture, 0);
            GX2SetPixelSampler(&self.samplers[texture.sampler], 0);
        }
        self.apply_material();
    }

    fn draw(&mut self, mesh: &Mesh, range: Range<u32>, transforms: &[Mat4]) {
        let indices = mesh
            .indices
            .pointer
            .as_ptr()
            .wrapping_add(range.start as usize);
        for transform in transforms {
            let Some(start) = self.stream(&mesh.vertices, mesh.colors.iter().copied(), transform)
            else {
                return;
            };
            // SAFETY: The indices are flushed GPU memory of the mesh and the draw's vertices are streamed.
            unsafe {
                GX2DrawIndexedEx(
                    GX2_PRIMITIVE_MODE_TRIANGLES,
                    range.len() as u32,
                    GX2_INDEX_TYPE_U32,
                    indices.cast(),
                    start,
                    1,
                );
            }
        }
    }

    fn draw_immediate(&mut self, vertices: &[Vertex]) {
        let colors = vertices.iter().map(|vertex| linear(vertex.color));
        if let Some(start) = self.stream(vertices, colors, &Mat4::IDENTITY) {
            // SAFETY: The vertices are streamed.
            unsafe {
                GX2DrawEx(
                    GX2_PRIMITIVE_MODE_TRIANGLES,
                    vertices.len() as u32,
                    start,
                    1,
                );
            }
        }
    }

    fn present(&mut self) {
        // SAFETY: The color buffer copy only views libwhb's buffer.
        unsafe {
            // libwhb's scan buffers are UNORM, so the stored sRGB bytes are copied through an
            // UNORM view that doesn't decode them to linear light
            let mut scanout = *WHBGfxGetTVColourBuffer();
            scanout.surface.format = GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8;
            GX2InitColorBufferRegs(&mut scanout);
            GX2CopyColorBufferToScanBuffer(&scanout, GX2_SCAN_TARGET_TV);
            GX2CopyColorBufferToScanBuffer(&scanout, GX2_SCAN_TARGET_DRC);
            WHBGfxFinishRender();
        }
    }
}

impl Drop for Gx2 {
    fn drop(&mut self) {
        // SAFETY: The GPU is stopped once, after the last frame.
        unsafe {
            WHBGfxFreeShaderGroup(&mut self.group);
            WHBGfxShutdown();
        }
    }
}
