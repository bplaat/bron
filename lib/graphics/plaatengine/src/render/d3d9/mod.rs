/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The backend for Windows XP: the fixed function pipeline of Direct3D 9, which every Windows XP
//! with DirectX 9.0c has. Lighting, fog, alpha test and blending map one to one to its render
//! states; the material color is the texture factor of a second texture stage. Meshes stay in
//! system memory and are drawn with the `UP` calls, the device processes vertices in software
//! anyway, and textures live in the managed pool so a reset device keeps them.

#![allow(unsafe_code)]

use std::ops::Range;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use windows_core::raw::ComPtr;

use self::headers::*;
use super::{
    Backend, Blend, Environment, Light, MAX_LIGHTS, MaterialState, Rect, TextureData, Vertex,
    gamma_lights,
};
use crate::math::{Color, Mat4};

mod headers;

/// Triangles that one draw call takes at most, 65535 vertices fit the oldest drivers.
const DRAW_TRIANGLES: usize = 21845;

/// A vertex of D3DFVF_XYZ, D3DFVF_NORMAL, D3DFVF_DIFFUSE and D3DFVF_TEX1.
#[repr(C)]
#[derive(Clone, Copy)]
struct D3dVertex {
    position: [f32; 3],
    normal: [f32; 3],
    color: u32,
    uv: [f32; 2],
}

const FVF: u32 = D3DFVF_XYZ | D3DFVF_NORMAL | D3DFVF_DIFFUSE | D3DFVF_TEX1;

const fn argb(color: Color) -> u32 {
    (color.a as u32) << 24 | (color.r as u32) << 16 | (color.g as u32) << 8 | color.b as u32
}

const fn diffuse([r, g, b]: [f32; 3]) -> D3DCOLORVALUE {
    D3DCOLORVALUE { r, g, b, a: 1.0 }
}

fn convert(vertex: &Vertex) -> D3dVertex {
    D3dVertex {
        position: vertex.position,
        normal: vertex.normal,
        color: argb(vertex.color),
        uv: vertex.uv,
    }
}

/// A mesh in system memory with 16-bit indices when they fit.
pub(crate) struct Mesh {
    vertices: Vec<D3dVertex>,
    indices: Indices,
}

enum Indices {
    Short(Vec<u16>),
    Long(Vec<u32>),
}

struct TextureInner {
    texture: ComPtr<IDirect3DTexture9>,
    repeat: bool,
    smooth: bool,
}

/// A managed texture.
#[derive(Clone)]
pub(crate) struct Texture(Rc<TextureInner>);

pub(crate) struct D3d9 {
    window: HWND,
    // The device goes before Direct3D.
    device: ComPtr<IDirect3DDevice9>,
    _direct3d: ComPtr<IDirect3D9>,
    params: D3DPRESENT_PARAMETERS,
    white: Texture,
    drawing: bool,
    view_projection: Mat4,
    fog: bool,
    scratch: Vec<D3dVertex>,
    // Keeps the content host of the window, which the device presents into.
    _attachment: bwindow::WindowAttachment,
}

impl D3d9 {
    /// Creates the backend for a window content attachment.
    pub(crate) fn new(attachment: bwindow::WindowAttachment) -> Self {
        // SAFETY: The handle is used on the main thread while the attachment is kept.
        let Some(bwindow::NativeContentHandle::Win32(window)) =
            (unsafe { attachment.content_handle() })
        else {
            panic!("Direct3D 9 requires a Win32 window");
        };
        // SAFETY: Direct3D is returned with one owned reference.
        let direct3d = unsafe { ComPtr::from_raw(Direct3DCreate9(D3D_SDK_VERSION)) }
            .expect("Direct3D 9 is not available");

        let (width, height) = client_size(window);
        let mut params = D3DPRESENT_PARAMETERS {
            BackBufferWidth: width.max(1),
            BackBufferHeight: height.max(1),
            BackBufferFormat: D3DFMT_UNKNOWN,
            BackBufferCount: 1,
            MultiSampleType: 0,
            MultiSampleQuality: 0,
            SwapEffect: D3DSWAPEFFECT_DISCARD,
            hDeviceWindow: window,
            Windowed: 1,
            EnableAutoDepthStencil: 1,
            AutoDepthStencilFormat: D3DFMT_D24X8,
            Flags: 0,
            FullScreen_RefreshRateInHz: 0,
            // The window paces the frames, waiting for the vertical blank in a window polls the
            // scan line
            PresentationInterval: D3DPRESENT_INTERVAL_IMMEDIATE,
        };
        // A 24-bit depth buffer, or 16-bit where the driver has no other. The device keeps the
        // floating point precision of the game.
        let device = [D3DFMT_D24X8, D3DFMT_D16]
            .into_iter()
            .find_map(|format| {
                params.AutoDepthStencilFormat = format;
                // SAFETY: The interface is alive, the window and parameters outlive the call,
                // which returns the device with one owned reference.
                unsafe {
                    ComPtr::create(|device| {
                        ((*direct3d.vtbl).CreateDevice)(
                            direct3d.as_ptr(),
                            D3DADAPTER_DEFAULT,
                            D3DDEVTYPE_HAL,
                            window,
                            D3DCREATE_SOFTWARE_VERTEXPROCESSING | D3DCREATE_FPU_PRESERVE,
                            &mut params,
                            device,
                        )
                    })
                }
                .ok()
            })
            .expect("Create Direct3D 9 device");
        let white = upload_texture(
            &device,
            &TextureData {
                width: 1,
                height: 1,
                pixels: vec![255; 4],
                repeat: true,
                smooth: false,
            },
        );
        let backend = Self {
            window,
            device,
            _direct3d: direct3d,
            params,
            white,
            drawing: false,
            view_projection: Mat4::IDENTITY,
            fog: false,
            scratch: Vec::new(),
            _attachment: attachment,
        };
        backend.set_states();
        backend
    }

    fn vtbl(&self) -> &IDirect3DDevice9Vtbl {
        // SAFETY: The device is alive while the backend is.
        unsafe { &*self.device.vtbl }
    }

    fn render_state(&self, state: u32, value: u32) {
        // SAFETY: The device is alive.
        unsafe { (self.vtbl().SetRenderState)(self.device.as_ptr(), state, value) };
    }

    fn stage_state(&self, stage: u32, state: u32, value: u32) {
        // SAFETY: The device is alive.
        unsafe { (self.vtbl().SetTextureStageState)(self.device.as_ptr(), stage, state, value) };
    }

    /// The states that never change, a reset device forgets them.
    fn set_states(&self) {
        for (state, value) in [
            (D3DRS_ZFUNC, D3DCMP_LESSEQUAL),
            (D3DRS_ALPHAREF, 128),
            (D3DRS_ALPHAFUNC, D3DCMP_GREATEREQUAL),
            (D3DRS_COLORVERTEX, 1),
            (D3DRS_DIFFUSEMATERIALSOURCE, D3DMCS_COLOR1),
            (D3DRS_AMBIENTMATERIALSOURCE, D3DMCS_COLOR1),
            (D3DRS_NORMALIZENORMALS, 1),
            (D3DRS_FOGTABLEMODE, D3DFOG_NONE),
            (D3DRS_FOGVERTEXMODE, D3DFOG_LINEAR),
            (D3DRS_RANGEFOGENABLE, 1),
        ] {
            self.render_state(state, value);
        }
        // The texture times the lit vertex color, then times the material color
        for (stage, state, value) in [
            (0, D3DTSS_COLOROP, D3DTOP_MODULATE),
            (0, D3DTSS_COLORARG1, D3DTA_TEXTURE),
            (0, D3DTSS_COLORARG2, D3DTA_DIFFUSE),
            (0, D3DTSS_ALPHAOP, D3DTOP_MODULATE),
            (0, D3DTSS_ALPHAARG1, D3DTA_TEXTURE),
            (0, D3DTSS_ALPHAARG2, D3DTA_DIFFUSE),
            (0, D3DTSS_TEXTURETRANSFORMFLAGS, D3DTTFF_COUNT2),
            (1, D3DTSS_COLOROP, D3DTOP_MODULATE),
            (1, D3DTSS_COLORARG1, D3DTA_CURRENT),
            (1, D3DTSS_COLORARG2, D3DTA_TFACTOR),
            (1, D3DTSS_ALPHAOP, D3DTOP_MODULATE),
            (1, D3DTSS_ALPHAARG1, D3DTA_CURRENT),
            (1, D3DTSS_ALPHAARG2, D3DTA_TFACTOR),
            (2, D3DTSS_COLOROP, D3DTOP_DISABLE),
            (2, D3DTSS_ALPHAOP, D3DTOP_DISABLE),
        ] {
            self.stage_state(stage, state, value);
        }
        let material = D3DMATERIAL9 {
            Diffuse: diffuse([1.0; 3]),
            Ambient: diffuse([1.0; 3]),
            ..D3DMATERIAL9::default()
        };
        // SAFETY: The device is alive, the material outlives the call.
        unsafe {
            (self.vtbl().SetMaterial)(self.device.as_ptr(), &material);
            (self.vtbl().SetFVF)(self.device.as_ptr(), FVF);
        }
    }

    /// Resets the device to the size of the window, false while it is lost.
    fn reset(&mut self) -> bool {
        let (width, height) = client_size(self.window);
        if width == 0 || height == 0 {
            return false;
        }
        self.params.BackBufferWidth = width;
        self.params.BackBufferHeight = height;
        // SAFETY: The device is alive, it only has resources of the managed pool.
        let result = unsafe { (self.vtbl().Reset)(self.device.as_ptr(), &mut self.params) };
        if result < 0 {
            return false;
        }
        self.set_states();
        true
    }

    fn set_world(&self, matrix: &Mat4) {
        let matrix = matrix.to_cols_array();
        // SAFETY: The device is alive, the matrix outlives the call.
        unsafe { (self.vtbl().SetTransform)(self.device.as_ptr(), D3DTS_WORLD, &matrix) };
    }
}

fn upload_texture(device: &ComPtr<IDirect3DDevice9>, data: &TextureData) -> Texture {
    // SAFETY: The device is alive, the call returns the texture with one owned reference.
    let texture = unsafe {
        ComPtr::create(|texture| {
            ((*device.vtbl).CreateTexture)(
                device.as_ptr(),
                data.width,
                data.height,
                1,
                0,
                D3DFMT_A8R8G8B8,
                D3DPOOL_MANAGED,
                texture,
                null_mut(),
            )
        })
    }
    .expect("Create Direct3D 9 texture");
    let mut locked = D3DLOCKED_RECT {
        Pitch: 0,
        pBits: null_mut(),
    };
    // SAFETY: The texture is alive, the locked rows are written within their pitch before the
    // texture is unlocked.
    unsafe {
        let vtbl = &*texture.vtbl;
        if (vtbl.LockRect)(texture.as_ptr(), 0, &mut locked, null(), 0) >= 0 {
            for (y, row) in data
                .pixels
                .chunks_exact(data.width as usize * 4)
                .enumerate()
            {
                let target = locked.pBits.cast::<u8>().add(y * locked.Pitch as usize);
                for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                    // A8R8G8B8 is blue, green, red, alpha in memory
                    let [r, g, b, a] = *pixel;
                    target
                        .add(x * 4)
                        .copy_from_nonoverlapping([b, g, r, a].as_ptr(), 4);
                }
            }
            (vtbl.UnlockRect)(texture.as_ptr(), 0);
        }
    }
    Texture(Rc::new(TextureInner {
        texture,
        repeat: data.repeat,
        smooth: data.smooth,
    }))
}

/// The size of the client area of a window in pixels.
fn client_size(window: HWND) -> (u32, u32) {
    let mut rect = RECT::default();
    // SAFETY: The window is alive, the rectangle outlives the call.
    unsafe { GetClientRect(window, &mut rect) };
    (
        (rect.right - rect.left).max(0) as u32,
        (rect.bottom - rect.top).max(0) as u32,
    )
}

impl Backend for D3d9 {
    type Mesh = Mesh;
    type Texture = Texture;

    fn create_mesh(&mut self, vertices: &[Vertex], indices: &[u32]) -> Mesh {
        Mesh {
            vertices: vertices.iter().map(convert).collect(),
            indices: if vertices.len() <= usize::from(u16::MAX) + 1 {
                Indices::Short(indices.iter().map(|i| *i as u16).collect())
            } else {
                Indices::Long(indices.to_vec())
            },
        }
    }

    fn create_texture(&mut self, texture: &TextureData) -> Texture {
        upload_texture(&self.device, texture)
    }

    fn size(&self) -> (u32, u32) {
        (self.params.BackBufferWidth, self.params.BackBufferHeight)
    }

    fn resize(&mut self) {
        if client_size(self.window) != self.size() {
            self.reset();
        }
    }

    fn begin(&mut self) -> bool {
        // A lost device, while the screen is locked or its mode changes, draws again once it
        // can be reset.
        // SAFETY: The device is alive.
        match unsafe { (self.vtbl().TestCooperativeLevel)(self.device.as_ptr()) } {
            0 => {}
            D3DERR_DEVICENOTRESET => {
                if !self.reset() {
                    return false;
                }
            }
            _ => return false,
        }
        // SAFETY: The device is alive.
        self.drawing = unsafe { (self.vtbl().BeginScene)(self.device.as_ptr()) } >= 0;
        self.drawing
    }

    fn clear(&mut self, color: Color) {
        // SAFETY: The device is alive.
        unsafe {
            (self.vtbl().Clear)(
                self.device.as_ptr(),
                0,
                null(),
                D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER,
                argb(color.with_alpha(255)),
                1.0,
                0,
            );
        }
    }

    fn viewport(&mut self, rect: Rect) {
        let viewport = D3DVIEWPORT9 {
            X: rect.x.max(0.0) as u32,
            Y: rect.y.max(0.0) as u32,
            Width: rect.width.max(1.0) as u32,
            Height: rect.height.max(1.0) as u32,
            MinZ: 0.0,
            MaxZ: 1.0,
        };
        // SAFETY: The device is alive, the viewport outlives the call.
        unsafe { (self.vtbl().SetViewport)(self.device.as_ptr(), &viewport) };
    }

    fn camera(&mut self, view: &Mat4, projection: &Mat4) {
        self.view_projection = *projection * *view;
    }

    fn environment(&mut self, environment: &Environment) {
        // The view only moves the camera to the origin, so the fog distance is the distance to
        // the camera and the projection does the rest
        let camera = environment.camera_position;
        let view = Mat4::from_translation(-camera).to_cols_array();
        let projection = (self.view_projection * Mat4::from_translation(camera)).to_cols_array();
        let (ambient, colors) = gamma_lights(environment);
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        // SAFETY: The device is alive, the matrices and lights outlive the calls.
        unsafe {
            let (device, vtbl) = (self.device.as_ptr(), self.vtbl());
            (vtbl.SetTransform)(device, D3DTS_VIEW, &view);
            (vtbl.SetTransform)(device, D3DTS_PROJECTION, &projection);
            for index in 0..MAX_LIGHTS {
                let light = environment.lights.get(index).map(|light| match *light {
                    Light::Directional { direction, .. } => D3DLIGHT9 {
                        Type: D3DLIGHT_DIRECTIONAL,
                        Diffuse: diffuse(colors[index]),
                        Direction: direction.to_array(),
                        ..D3DLIGHT9::default()
                    },
                    Light::Point {
                        position, range, ..
                    } => D3DLIGHT9 {
                        Type: D3DLIGHT_POINT,
                        Diffuse: diffuse(colors[index]),
                        Position: position.to_array(),
                        Range: range,
                        // Close to the squared fade of the other backends
                        Attenuation0: 1.0,
                        Attenuation2: 25.0 / (range * range).max(1e-6),
                        ..D3DLIGHT9::default()
                    },
                });
                if let Some(light) = &light {
                    (vtbl.SetLight)(device, index as u32, light);
                }
                (vtbl.LightEnable)(device, index as u32, i32::from(light.is_some()));
            }
        }
        self.render_state(
            D3DRS_AMBIENT,
            argb(Color::rgb(
                byte(ambient[0]),
                byte(ambient[1]),
                byte(ambient[2]),
            )),
        );
        self.fog = environment.fog.is_some();
        if let Some(fog) = environment.fog {
            self.render_state(D3DRS_FOGCOLOR, argb(fog.color));
            self.render_state(D3DRS_FOGSTART, fog.start.to_bits());
            self.render_state(D3DRS_FOGEND, fog.end.to_bits());
        }
    }

    fn material(&mut self, state: &MaterialState, texture: Option<&Texture>) {
        let (blend, source, destination) = match state.blend {
            Blend::Opaque => (0, D3DBLEND_ONE, D3DBLEND_ONE),
            Blend::Alpha => (1, D3DBLEND_SRCALPHA, D3DBLEND_INVSRCALPHA),
            Blend::Additive => (1, D3DBLEND_SRCALPHA, D3DBLEND_ONE),
        };
        for (render_state, value) in [
            (D3DRS_LIGHTING, u32::from(state.lit)),
            (D3DRS_FOGENABLE, u32::from(state.fog && self.fog)),
            (D3DRS_ALPHATESTENABLE, u32::from(state.cutout)),
            (D3DRS_ALPHABLENDENABLE, blend),
            (D3DRS_SRCBLEND, source),
            (D3DRS_DESTBLEND, destination),
            (D3DRS_ZENABLE, u32::from(state.depth_test)),
            (D3DRS_ZWRITEENABLE, u32::from(state.depth_write)),
            (
                D3DRS_CULLMODE,
                if state.cull {
                    D3DCULL_CCW
                } else {
                    D3DCULL_NONE
                },
            ),
            (D3DRS_TEXTUREFACTOR, argb(state.color)),
        ] {
            self.render_state(render_state, value);
        }
        let texture = texture.unwrap_or(&self.white).0.clone();
        let address = if texture.repeat {
            D3DTADDRESS_WRAP
        } else {
            D3DTADDRESS_CLAMP
        };
        let filter = if texture.smooth {
            D3DTEXF_LINEAR
        } else {
            D3DTEXF_POINT
        };
        let [sx, sy, ox, oy] = state.uv_transform;
        // The texture coordinates are a 2D vector, the offset goes in the third row
        let uv = [
            sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, ox, oy, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        // SAFETY: The device and texture are alive, the matrix outlives the call.
        unsafe {
            let (device, vtbl) = (self.device.as_ptr(), self.vtbl());
            (vtbl.SetTexture)(device, 0, texture.texture.as_ptr());
            for (sampler_state, value) in [
                (D3DSAMP_ADDRESSU, address),
                (D3DSAMP_ADDRESSV, address),
                (D3DSAMP_MAGFILTER, filter),
                (D3DSAMP_MINFILTER, filter),
            ] {
                (vtbl.SetSamplerState)(device, 0, sampler_state, value);
            }
            (vtbl.SetTransform)(device, D3DTS_TEXTURE0, &uv);
        }
    }

    fn draw(&mut self, mesh: &Mesh, range: Range<u32>, transforms: &[Mat4]) {
        if !self.drawing {
            return;
        }
        let (start, end) = (range.start as usize, range.end as usize);
        for transform in transforms {
            self.set_world(transform);
            for triangles in (start..end).step_by(DRAW_TRIANGLES * 3) {
                let count = (end - triangles).min(DRAW_TRIANGLES * 3);
                let (indices, format) = match &mesh.indices {
                    Indices::Short(indices) => {
                        (indices[triangles..].as_ptr().cast(), D3DFMT_INDEX16)
                    }
                    Indices::Long(indices) => {
                        (indices[triangles..].as_ptr().cast(), D3DFMT_INDEX32)
                    }
                };
                // SAFETY: The device is alive, the indices and vertices outlive the call.
                unsafe {
                    (self.vtbl().DrawIndexedPrimitiveUP)(
                        self.device.as_ptr(),
                        D3DPT_TRIANGLELIST,
                        0,
                        mesh.vertices.len() as u32,
                        (count / 3) as u32,
                        indices,
                        format,
                        mesh.vertices.as_ptr().cast(),
                        size_of::<D3dVertex>() as u32,
                    );
                }
            }
        }
    }

    fn draw_immediate(&mut self, vertices: &[Vertex]) {
        if !self.drawing {
            return;
        }
        self.set_world(&Mat4::IDENTITY);
        self.scratch.clear();
        self.scratch.extend(vertices.iter().map(convert));
        for triangles in self.scratch.chunks(DRAW_TRIANGLES * 3) {
            // SAFETY: The device is alive, the vertices outlive the call.
            unsafe {
                (self.vtbl().DrawPrimitiveUP)(
                    self.device.as_ptr(),
                    D3DPT_TRIANGLELIST,
                    (triangles.len() / 3) as u32,
                    triangles.as_ptr().cast(),
                    size_of::<D3dVertex>() as u32,
                );
            }
        }
    }

    fn present(&mut self) {
        if !std::mem::take(&mut self.drawing) {
            return;
        }
        // SAFETY: The device is alive.
        unsafe {
            (self.vtbl().EndScene)(self.device.as_ptr());
            (self.vtbl().Present)(self.device.as_ptr(), null(), null(), null_mut(), null());
        }
    }
}
