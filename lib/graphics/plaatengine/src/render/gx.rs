/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Wii's GX, a fixed function pipeline: meshes are indexed vertex arrays lit by the hardware
//! lights, textures are converted to its tiled RGBA8 layout and immediate draws stream their
//! vertices. GX only takes the few numbers of a standard perspective or orthographic projection,
//! so views with other projections are multiplied into the position matrix and lit in world space.

#![allow(unsafe_code)]

use std::ops::Range;
use std::ptr;
use std::rc::Rc;

use libogc_sys::*;

use super::{
    Backend, Blend, Environment, Light, MAX_LIGHTS, MaterialState, Rect, TextureData, Vertex,
    gamma_lights,
};
use crate::math::{Color, Mat4, Vec3, Vec4};

const FIFO_SIZE: usize = 256 * 1024;
/// How far away the position of a directional light is, GX lights are points.
const FAR_AWAY: f32 = 1e10;
/// Indexed vertex arrays address their vertices with 16-bit indices.
const MAX_INDEXED_VERTICES: usize = 1 << 16;
/// The most vertices of one `GX_Begin`, a multiple of three.
const MAX_BATCH: usize = 65535;
/// GX reads textures of at most this size.
const MAX_TEXTURE_SIZE: u32 = 1024;

/// Memory the GPU reads: 32 byte aligned and written back from the CPU cache.
struct GpuBuffer(Vec<Block>);

#[repr(C, align(32))]
#[derive(Clone, Copy)]
struct Block([u8; 32]);

impl GpuBuffer {
    fn new(bytes: &[u8]) -> Self {
        let mut blocks = vec![Block([0; 32]); bytes.len().div_ceil(32).max(1)];
        for (block, chunk) in blocks.iter_mut().zip(bytes.chunks(32)) {
            block.0[..chunk.len()].copy_from_slice(chunk);
        }
        let buffer = Self(blocks);
        // SAFETY: The blocks are memory of this buffer.
        unsafe { DCFlushRange(buffer.as_ptr(), buffer.size()) };
        buffer
    }

    const fn as_ptr(&self) -> *mut std::ffi::c_void {
        self.0.as_ptr().cast_mut().cast()
    }

    const fn size(&self) -> u32 {
        (self.0.len() * 32) as u32
    }
}

fn bytes<const N: usize>(values: impl Iterator<Item = [f32; N]>) -> GpuBuffer {
    GpuBuffer::new(
        &values
            .flat_map(|value| value.into_iter().flat_map(f32::to_be_bytes))
            .collect::<Vec<u8>>(),
    )
}

pub(crate) struct Mesh {
    positions: GpuBuffer,
    normals: GpuBuffer,
    colors: GpuBuffer,
    uvs: GpuBuffer,
    indices: Vec<u32>,
    /// The vertices of meshes too big for 16-bit indices, drawn like immediate draws.
    direct: Option<Vec<Vertex>>,
    id: usize,
}

struct TextureInner {
    object: GXTexObj,
    _pixels: GpuBuffer,
}

#[derive(Clone)]
pub(crate) struct Texture(Rc<TextureInner>);

/// The display memory of the video interface.
struct Framebuffer(*mut std::ffi::c_void);

impl Framebuffer {
    fn new(mode: &GXRModeObj) -> Option<Self> {
        // SAFETY: The mode is libogc's preferred video mode.
        let pointer = unsafe { SYS_AllocateFramebuffer(mode) };
        (!pointer.is_null()).then_some(Self(pointer))
    }

    /// The uncached address the video interface scans out.
    fn scanout(&self) -> *mut std::ffi::c_void {
        (self.0 as u32).wrapping_add(SYS_BASE_UNCACHED.wrapping_sub(SYS_BASE_CACHED))
            as *mut std::ffi::c_void
    }
}

/// How the camera is loaded.
#[derive(Clone, Copy)]
enum View {
    /// A standard projection: the position matrices go to eye space, the lights are in it too.
    Eye(Mat4),
    /// Any other projection: the position matrices go to clip space, the lights stay in world
    /// space and only the normals are turned by the models.
    World(Mat4),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Indexed,
    Direct,
}

/// The rows of the 3x4 part of a matrix, like libogc's `Mtx`.
fn mtx(m: &Mat4) -> Mtx {
    std::array::from_fn(|row| {
        let Vec4 { x, y, z, w } = m.row(row);
        [x, y, z, w]
    })
}

/// The inverse transpose of the 3x3 part of a matrix for the normals, with each axis scaled back
/// to length one: GX doesn't normalize normals, so a block stretched by its model keeps lit
/// faces as bright as the others.
fn normal_mtx(m: &Mat4) -> Mtx {
    // The rows of the inverse transpose are the columns of the inverse
    let inverse = m.inverse();
    let rows: [[f32; 3]; 3] = std::array::from_fn(|row| {
        let Vec4 { x, y, z, .. } = inverse.cols[row];
        [x, y, z]
    });
    let mut mtx = [[0.0; 4]; 3];
    for column in 0..3 {
        let length = (0..3)
            .map(|row| rows[row][column] * rows[row][column])
            .sum::<f32>()
            .sqrt()
            .max(1e-12);
        for row in 0..3 {
            mtx[row][column] = rows[row][column] / length;
        }
    }
    mtx
}

const fn gx_color(color: Color) -> GXColor {
    GXColor {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
}

fn unit(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Whether two numbers are about the same.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-6
}

/// The GX projection of a plaatengine projection and how the camera is loaded. GX clips depth
/// from -1 at the near plane to 0 at the far plane, plaatengine from 0 to 1.
fn projection(view: &Mat4, p: &Mat4) -> (Mtx44, u8, View, Option<[f32; 2]>) {
    let rows = [p.row(0), p.row(1), p.row(2), p.row(3)];
    let standard = near(rows[0].y, 0.0)
        && near(rows[1].x, 0.0)
        && near(rows[2].x, 0.0)
        && near(rows[2].y, 0.0);
    let [e, f] = [rows[2].z, rows[2].w];
    if standard
        && near(rows[3].x, 0.0)
        && near(rows[3].y, 0.0)
        && near(rows[3].z, -1.0)
        && near(rows[3].w, 0.0)
        && near(rows[0].w, 0.0)
        && near(rows[1].w, 0.0)
    {
        // A perspective projection, its clip depth minus w is GX's
        let matrix = [
            [rows[0].x, 0.0, rows[0].z, 0.0],
            [0.0, rows[1].y, rows[1].z, 0.0],
            [0.0, 0.0, e + 1.0, f],
            [0.0, 0.0, -1.0, 0.0],
        ];
        let planes = [f / e, f / (e + 1.0)];
        return (matrix, GX_PERSPECTIVE, View::Eye(*view), Some(planes));
    }
    let affine = near(rows[3].x, 0.0)
        && near(rows[3].y, 0.0)
        && near(rows[3].z, 0.0)
        && near(rows[3].w, 1.0);
    if standard && affine && near(rows[0].z, 0.0) && near(rows[1].z, 0.0) {
        // An orthographic projection, its clip depth minus one is GX's
        let matrix = [
            [rows[0].x, 0.0, 0.0, rows[0].w],
            [0.0, rows[1].y, 0.0, rows[1].w],
            [0.0, 0.0, e, f - 1.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let near_plane = f / e;
        let planes = [near_plane, near_plane - 1.0 / e];
        return (matrix, GX_ORTHOGRAPHIC, View::Eye(*view), Some(planes));
    }
    // Any other projection is multiplied into the position matrix, GX only moves the depth
    let matrix = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, -1.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    (matrix, GX_ORTHOGRAPHIC, View::World(*p * *view), None)
}

pub(crate) struct Gx {
    buffers: [Framebuffer; 2],
    current: usize,
    first_frame: bool,
    _fifo: GpuBuffer,
    size: (u32, u32),
    white: Texture,
    view: View,
    projection_kind: u8,
    planes: Option<[f32; 2]>,
    environment: Environment,
    state: MaterialState,
    format: Option<Format>,
    bound_mesh: Option<usize>,
    next_mesh: usize,
}

impl Gx {
    pub(crate) fn new() -> Option<Self> {
        // SAFETY: GX is started once before it is used, the framebuffers and FIFO live as long as the backend.
        unsafe {
            VIDEO_Init();
            VIDEO_SetBlack(true);
            let mode = VIDEO_GetPreferredMode(ptr::null_mut());
            let mode_ref = mode.as_ref()?;
            let buffers = [Framebuffer::new(mode_ref)?, Framebuffer::new(mode_ref)?];
            let fifo = GpuBuffer::new(&vec![0; FIFO_SIZE]);
            VIDEO_Configure(mode);
            VIDEO_SetNextFramebuffer(buffers[0].scanout());
            VIDEO_Flush();
            VIDEO_WaitVSync();
            if mode_ref.vi_tv_mode & VI_NON_INTERLACE != 0 {
                VIDEO_WaitVSync();
            }

            GX_Init(fifo.as_ptr(), fifo.size());
            let (width, height) = (mode_ref.fb_width, mode_ref.efb_height);
            GX_SetViewport(0.0, 0.0, f32::from(width), f32::from(height), 0.0, 1.0);
            GX_SetScissor(0, 0, u32::from(width), u32::from(height));
            let scale = GX_GetYScaleFactor(mode_ref.efb_height, mode_ref.xfb_height);
            let xfb_height = GX_SetDispCopyYScale(scale);
            GX_SetDispCopySrc(0, 0, width, height);
            GX_SetDispCopyDst(width, xfb_height as u16);
            GX_SetCopyFilter(
                mode_ref.aa,
                mode_ref.sample_pattern.as_ptr(),
                GX_TRUE,
                mode_ref.vfilter.as_ptr(),
            );
            GX_SetFieldMode(
                mode_ref.field_rendering,
                if mode_ref.vi_height == 2 * mode_ref.xfb_height {
                    GX_ENABLE
                } else {
                    GX_DISABLE
                },
            );
            GX_SetPixelFmt(
                if mode_ref.aa != 0 {
                    GX_PF_RGB565_Z16
                } else {
                    GX_PF_RGB8_Z24
                },
                GX_ZC_LINEAR,
            );
            // Clears the embedded framebuffer, which still holds the loader's last frame
            GX_CopyDisp(buffers[0].scanout(), GX_TRUE);

            // Both vertex formats have floats and an RGBA8 color, only their descriptions differ
            for format in [GX_VTXFMT0, GX_VTXFMT1] {
                GX_SetVtxAttrFmt(format, GX_VA_POS as u32, GX_POS_XYZ, GX_F32, 0);
                GX_SetVtxAttrFmt(format, GX_VA_NRM as u32, GX_NRM_XYZ, GX_F32, 0);
                GX_SetVtxAttrFmt(format, GX_VA_CLR0 as u32, GX_CLR_RGBA, GX_RGBA8, 0);
                GX_SetVtxAttrFmt(format, GX_VA_TEX0 as u32, GX_TEX_ST, GX_F32, 0);
            }
            GX_SetNumChans(1);
            GX_SetNumTexGens(1);
            GX_SetTexCoordGen(GX_TEXCOORD0, GX_TG_MTX2X4, GX_TG_TEX0, GX_TEXMTX0);
            GX_SetTevOrder(GX_TEVSTAGE0, GX_TEXCOORD0 as u8, GX_TEXMAP0, GX_COLOR0A0);
            GX_SetTevOp(GX_TEVSTAGE0, GX_MODULATE);

            let mut gx = Self {
                buffers,
                current: 0,
                first_frame: true,
                _fifo: fifo,
                size: (u32::from(width), u32::from(height)),
                white: Self::texture(&[255; 16 * 4], 4, 4, false, false),
                view: View::Eye(Mat4::IDENTITY),
                projection_kind: GX_PERSPECTIVE,
                planes: None,
                environment: Environment::default(),
                state: MaterialState::default(),
                format: None,
                bound_mesh: None,
                next_mesh: 0,
            };
            gx.material(&MaterialState::default(), None);
            Some(gx)
        }
    }

    fn texture(pixels: &[u8], width: u32, height: u32, repeat: bool, smooth: bool) -> Texture {
        // GX only repeats textures with power of two sizes
        let wrap = if repeat && width.is_power_of_two() && height.is_power_of_two() {
            GX_REPEAT
        } else {
            GX_CLAMP
        };
        let filter = if smooth { GX_LINEAR } else { GX_NEAR };
        let data = GpuBuffer::new(&gxtexconv::encode(
            gxtexconv::Format::Rgba8,
            pixels,
            width as usize,
            height as usize,
        ));
        let mut object = GXTexObj { val: [0; 8] };
        // SAFETY: The pixels are flushed and live as long as the texture object.
        unsafe {
            GX_InitTexObj(
                &mut object,
                data.as_ptr(),
                width as u16,
                height as u16,
                GX_TF_RGBA8,
                wrap,
                wrap,
                GX_FALSE,
            );
            GX_InitTexObjLOD(
                &mut object,
                filter,
                filter,
                0.0,
                0.0,
                0.0,
                GX_FALSE,
                GX_FALSE,
                GX_ANISO_1,
            );
        }
        Texture(Rc::new(TextureInner {
            object,
            _pixels: data,
        }))
    }

    fn format(&mut self, format: Format) {
        if self.format == Some(format) {
            return;
        }
        self.format = Some(format);
        self.bound_mesh = None;
        let mode = match format {
            Format::Indexed => GX_INDEX16,
            Format::Direct => GX_DIRECT,
        };
        // SAFETY: The matrices outlive the calls.
        unsafe {
            GX_ClearVtxDesc();
            for attribute in [GX_VA_POS, GX_VA_NRM, GX_VA_CLR0, GX_VA_TEX0] {
                GX_SetVtxDesc(attribute, mode);
            }
        }
    }

    /// Loads the position and normal matrices of a model.
    fn model(&self, model: &Mat4) {
        let (position, normal) = match self.view {
            View::Eye(view) => {
                let model_view = view * *model;
                (mtx(&model_view), normal_mtx(&model_view))
            }
            View::World(view_projection) => (mtx(&(view_projection * *model)), normal_mtx(model)),
        };
        // SAFETY: GX is started.
        unsafe {
            GX_LoadPosMtxImm(&position, GX_PNMTX0);
            GX_LoadNrmMtxImm(&normal, GX_PNMTX0);
        }
    }

    /// Loads the lights and the channel colors for the environment and the material color.
    fn lighting(&self) {
        let state = &self.state;
        let material = state.color;
        let tint = |[r, g, b]: [f32; 3]| {
            let channel = |c: f32, m: u8| unit(c * f32::from(m) / 255.0);
            GXColor {
                r: channel(r, material.r),
                g: channel(g, material.g),
                b: channel(b, material.b),
                a: material.a,
            }
        };
        let environment = &self.environment;
        let (ambient, mask) = if state.lit {
            let (ambient, colors) = gamma_lights(environment);
            let mut mask = 0;
            for (index, light) in environment.lights.iter().take(MAX_LIGHTS).enumerate() {
                let mut object = GXLightObj::default();
                let (position, attenuation) = match *light {
                    Light::Directional { direction, .. } => {
                        (-self.direction(direction) * FAR_AWAY, 0.0)
                    }
                    Light::Point {
                        position, range, ..
                    } => (self.point(position), 25.0 / (range * range).max(1e-6)),
                };
                // SAFETY: The light object outlives the calls.
                unsafe {
                    GX_InitLightPos(&mut object, position.x, position.y, position.z);
                    GX_InitLightColor(&mut object, tint(colors[index]));
                    GX_InitLightAttn(&mut object, 1.0, 0.0, 0.0, 1.0, 0.0, attenuation);
                    GX_LoadLightObj(&object, GX_LIGHT0 << index);
                }
                mask |= GX_LIGHT0 << index;
            }
            (tint(ambient), mask)
        } else {
            // Unlit draws are lit by the ambient light alone, which is the material color
            (gx_color(material), 0)
        };
        // SAFETY: GX is started.
        unsafe {
            GX_SetChanAmbColor(i32::from(GX_COLOR0A0), ambient);
            GX_SetChanCtrl(
                i32::from(GX_COLOR0),
                GX_ENABLE,
                GX_SRC_REG,
                GX_SRC_VTX,
                mask,
                GX_DF_CLAMP,
                GX_AF_SPOT,
            );
            GX_SetChanCtrl(
                i32::from(GX_ALPHA0),
                GX_ENABLE,
                GX_SRC_REG,
                GX_SRC_VTX,
                0,
                GX_DF_NONE,
                GX_AF_NONE,
            );
        }
    }

    /// A direction of the world in the space of the lights, with a length of one.
    fn direction(&self, direction: Vec3) -> Vec3 {
        match self.view {
            View::Eye(view) => view.transform_vector(direction).normalize(),
            View::World(_) => direction.normalize(),
        }
    }

    /// A position of the world in the space of the lights.
    fn point(&self, position: Vec3) -> Vec3 {
        match self.view {
            View::Eye(view) => view.transform_point(position),
            View::World(_) => position,
        }
    }

    fn fog(&self) {
        let fog = self
            .environment
            .fog
            .filter(|_| self.state.fog)
            .zip(self.planes);
        let (kind, start, end, [near, far], color) = fog.map_or(
            (GX_FOG_NONE, 0.0, 1.0, [0.1, 1.0], Color::BLACK),
            |(fog, planes)| {
                let kind = if self.projection_kind == GX_PERSPECTIVE {
                    GX_FOG_LIN
                } else {
                    GX_FOG_ORTHO_LIN
                };
                (kind, fog.start, fog.end, planes, fog.color)
            },
        );
        // SAFETY: GX is started.
        unsafe { GX_SetFog(kind, start, end, near, far, gx_color(color)) };
    }
}

#[inline]
unsafe fn pipe_f32(value: f32) {
    // SAFETY: GX is started, the write gather pipe takes any number of writes.
    unsafe { ptr::write_volatile(wgPipe.cast::<f32>(), value) }
}

#[inline]
unsafe fn pipe_u32(value: u32) {
    // SAFETY: GX is started, the write gather pipe takes any number of writes.
    unsafe { ptr::write_volatile(wgPipe.cast::<u32>(), value) }
}

#[inline]
unsafe fn pipe_u16(value: u16) {
    // SAFETY: GX is started, the write gather pipe takes any number of writes.
    unsafe { ptr::write_volatile(wgPipe.cast::<u16>(), value) }
}

/// Streams vertices with all their attributes.
unsafe fn pipe(vertices: impl ExactSizeIterator<Item = Vertex>) {
    // SAFETY: The caller started GX with the direct vertex format, which has all these attributes.
    unsafe {
        GX_Begin(GX_TRIANGLES, GX_VTXFMT1, vertices.len() as u16);
        for vertex in vertices {
            for value in vertex.position.into_iter().chain(vertex.normal) {
                pipe_f32(value);
            }
            let Color { r, g, b, a } = vertex.color;
            pipe_u32(u32::from_be_bytes([r, g, b, a]));
            pipe_f32(vertex.uv[0]);
            pipe_f32(vertex.uv[1]);
        }
    }
}

impl Backend for Gx {
    type Mesh = Mesh;
    type Texture = Texture;

    fn create_mesh(&mut self, vertices: &[Vertex], indices: &[u32]) -> Mesh {
        self.next_mesh += 1;
        let direct = (vertices.len() > MAX_INDEXED_VERTICES).then(|| vertices.to_vec());
        let arrays = if direct.is_some() { &[][..] } else { vertices };
        Mesh {
            positions: bytes(arrays.iter().map(|v| v.position)),
            normals: bytes(arrays.iter().map(|v| v.normal)),
            colors: GpuBuffer::new(
                &arrays
                    .iter()
                    .flat_map(|v| [v.color.r, v.color.g, v.color.b, v.color.a])
                    .collect::<Vec<u8>>(),
            ),
            uvs: bytes(arrays.iter().map(|v| v.uv)),
            indices: indices.to_vec(),
            direct,
            id: self.next_mesh,
        }
    }

    fn create_texture(&mut self, texture: &TextureData) -> Texture {
        // Bigger textures keep every nth pixel
        let step = texture
            .width
            .max(texture.height)
            .div_ceil(MAX_TEXTURE_SIZE)
            .max(1);
        if step == 1 {
            return Self::texture(
                &texture.pixels,
                texture.width,
                texture.height,
                texture.repeat,
                texture.smooth,
            );
        }
        let (width, height) = (texture.width / step, texture.height / step);
        let pixels: Vec<u8> = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| ((y * step * texture.width + x * step) * 4) as usize)
            })
            .flat_map(|index| texture.pixels[index..index + 4].iter().copied())
            .collect();
        Self::texture(&pixels, width, height, texture.repeat, texture.smooth)
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn resize(&mut self) {}

    fn begin(&mut self) -> bool {
        true
    }

    fn clear(&mut self, color: Color) {
        // GX clears while copying a frame to the display, so this is the color of the next frame
        // SAFETY: GX is started.
        unsafe { GX_SetCopyClear(gx_color(color.with_alpha(255)), GX_MAX_Z24) };
    }

    fn viewport(&mut self, rect: Rect) {
        // SAFETY: GX is started.
        unsafe {
            GX_SetViewport(rect.x, rect.y, rect.width, rect.height, 0.0, 1.0);
            GX_SetScissor(
                rect.x.max(0.0) as u32,
                rect.y.max(0.0) as u32,
                rect.width.max(0.0) as u32,
                rect.height.max(0.0) as u32,
            );
        }
    }

    fn camera(&mut self, view: &Mat4, projection_matrix: &Mat4) {
        let (matrix, kind, view, planes) = projection(view, projection_matrix);
        self.view = view;
        self.projection_kind = kind;
        self.planes = planes;
        // SAFETY: The matrix outlives the call.
        unsafe { GX_LoadProjectionMtx(&matrix, kind) };
    }

    fn environment(&mut self, environment: &Environment) {
        self.environment = environment.clone();
        self.lighting();
        self.fog();
    }

    fn material(&mut self, state: &MaterialState, texture: Option<&Texture>) {
        self.state = *state;
        self.lighting();
        self.fog();
        let [sx, sy, ox, oy] = state.uv_transform;
        let uv = [[sx, 0.0, 0.0, ox], [0.0, sy, 0.0, oy], [0.0, 0.0, 1.0, 0.0]];
        let texture = texture.unwrap_or(&self.white);
        // SAFETY: The matrix outlives the call, the texture lives until the GPU finished the frame.
        unsafe {
            GX_LoadTexMtxImm(&uv, GX_TEXMTX0, GX_MTX2X4);
            GX_LoadTexObj(&texture.0.object, GX_TEXMAP0 as u8);
            // GX calls faces that turn clockwise on the screen front faces, plaatengine's front
            // faces turn counterclockwise
            GX_SetCullMode(if state.cull {
                GX_CULL_FRONT
            } else {
                GX_CULL_NONE
            });
            if state.depth_test {
                GX_SetZMode(GX_ENABLE, GX_LEQUAL, u8::from(state.depth_write));
            } else {
                GX_SetZMode(GX_DISABLE, GX_ALWAYS, u8::from(state.depth_write));
            }
            match state.blend {
                Blend::Opaque => {
                    GX_SetBlendMode(GX_BM_NONE, GX_BL_ONE, GX_BL_ZERO, GX_LO_CLEAR);
                }
                Blend::Alpha => {
                    GX_SetBlendMode(GX_BM_BLEND, GX_BL_SRCALPHA, GX_BL_INVSRCALPHA, GX_LO_CLEAR);
                }
                Blend::Additive => {
                    GX_SetBlendMode(GX_BM_BLEND, GX_BL_SRCALPHA, GX_BL_ONE, GX_LO_CLEAR);
                }
            }
            // Solid draws test depth before texturing, cutouts after it, so they only write
            // depth for their visible texels
            if state.cutout {
                GX_SetZCompLoc(GX_FALSE);
                GX_SetAlphaCompare(GX_GREATER, 127, GX_AOP_AND, GX_ALWAYS, 0);
            } else {
                GX_SetZCompLoc(GX_TRUE);
                GX_SetAlphaCompare(GX_ALWAYS, 0, GX_AOP_AND, GX_ALWAYS, 0);
            }
        }
    }

    fn draw(&mut self, mesh: &Mesh, range: Range<u32>, transforms: &[Mat4]) {
        let indices = &mesh.indices[range.start as usize..range.end as usize];
        if let Some(vertices) = &mesh.direct {
            self.format(Format::Direct);
            for transform in transforms {
                self.model(transform);
                for batch in indices.chunks(MAX_BATCH) {
                    // SAFETY: The direct vertex format is set.
                    unsafe { pipe(batch.iter().map(|&index| vertices[index as usize])) };
                }
            }
            return;
        }
        self.format(Format::Indexed);
        if self.bound_mesh != Some(mesh.id) {
            self.bound_mesh = Some(mesh.id);
            // SAFETY: The arrays are flushed and live as long as the mesh, which the renderer keeps during the frame.
            unsafe {
                GX_SetArray(GX_VA_POS as u32, mesh.positions.as_ptr(), 12);
                GX_SetArray(GX_VA_NRM as u32, mesh.normals.as_ptr(), 12);
                GX_SetArray(GX_VA_CLR0 as u32, mesh.colors.as_ptr(), 4);
                GX_SetArray(GX_VA_TEX0 as u32, mesh.uvs.as_ptr(), 8);
                GX_InvVtxCache();
            }
        }
        for transform in transforms {
            self.model(transform);
            for batch in indices.chunks(MAX_BATCH) {
                // SAFETY: The indexed vertex format is set and the arrays of the mesh are bound.
                unsafe {
                    GX_Begin(GX_TRIANGLES, GX_VTXFMT0, batch.len() as u16);
                    for &index in batch {
                        // The same index for the position, normal, color and texture coordinate
                        for _ in 0..4 {
                            pipe_u16(index as u16);
                        }
                    }
                }
            }
        }
    }

    fn draw_immediate(&mut self, vertices: &[Vertex]) {
        self.format(Format::Direct);
        self.model(&Mat4::IDENTITY);
        for batch in vertices.chunks(MAX_BATCH) {
            // SAFETY: The direct vertex format is set.
            unsafe { pipe(batch.iter().copied()) };
        }
    }

    fn present(&mut self) {
        // SAFETY: The framebuffers live as long as the backend.
        unsafe {
            self.current ^= 1;
            GX_SetZMode(GX_ENABLE, GX_LEQUAL, GX_TRUE);
            GX_CopyDisp(self.buffers[self.current].scanout(), GX_TRUE);
            // The copy follows the drawing, so this waits for both before the frame is shown
            GX_DrawDone();
            VIDEO_SetNextFramebuffer(self.buffers[self.current].scanout());
            if self.first_frame {
                VIDEO_SetBlack(false);
                self.first_frame = false;
            }
            VIDEO_Flush();
            VIDEO_WaitVSync();
        }
    }
}
