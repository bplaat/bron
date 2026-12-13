/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Rendering with the fixed function pipeline of Direct3D 9, which every Windows XP with
//! DirectX 9.0c has. The identity transforms of a new device pass the clip space positions
//! through, the stage takes the vertex color, like the shader of the bwebgpu renderer.

#![allow(unsafe_code)]

use std::ptr::{null, null_mut};

use windows_core::raw::ComPtr;

use self::headers::*;
use super::BACKGROUND_COLOR;

mod headers;

// Triangles that a draw call takes at most, 65535 vertices fit the oldest drivers.
const DRAW_TRIANGLES: usize = 21845;

/// A vertex of D3DFVF_XYZ and D3DFVF_DIFFUSE.
#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    color: u32,
}

pub(crate) struct Gpu {
    window: HWND,
    // The device goes before Direct3D.
    device: ComPtr<IDirect3DDevice9>,
    _direct3d: ComPtr<IDirect3D9>,
    params: D3DPRESENT_PARAMETERS,
    vertices: Vec<Vertex>,
    // Keeps the content host of the window, which the device presents into.
    _attachment: bwindow::WindowAttachment,
}

impl Gpu {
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
            BackBufferWidth: width,
            BackBufferHeight: height,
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
        // floating point precision of the game, the vertices are transformed by the runtime.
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

        let gpu = Self {
            window,
            device,
            _direct3d: direct3d,
            params,
            vertices: Vec::new(),
            _attachment: attachment,
        };
        gpu.set_states();
        gpu
    }

    // The pipeline of the bwebgpu renderer: no lighting or culling, a less or equal depth test
    // and alpha blending of the vertex color. A reset device forgets them.
    fn set_states(&self) {
        let device = self.device.as_ptr();
        // SAFETY: The device is alive.
        unsafe {
            let vtbl = &*(*device).vtbl;
            for (state, value) in [
                (D3DRS_LIGHTING, 0),
                (D3DRS_CULLMODE, D3DCULL_NONE),
                (D3DRS_ZENABLE, 1),
                (D3DRS_ZWRITEENABLE, 1),
                (D3DRS_ZFUNC, D3DCMP_LESSEQUAL),
                (D3DRS_ALPHABLENDENABLE, 1),
                (D3DRS_SRCBLEND, D3DBLEND_SRCALPHA),
                (D3DRS_DESTBLEND, D3DBLEND_INVSRCALPHA),
            ] {
                (vtbl.SetRenderState)(device, state, value);
            }
            for (state, value) in [
                (D3DTSS_COLOROP, D3DTOP_SELECTARG1),
                (D3DTSS_COLORARG1, D3DTA_DIFFUSE),
                (D3DTSS_ALPHAOP, D3DTOP_SELECTARG1),
                (D3DTSS_ALPHAARG1, D3DTA_DIFFUSE),
            ] {
                (vtbl.SetTextureStageState)(device, 0, state, value);
            }
            (vtbl.SetFVF)(device, D3DFVF_XYZ | D3DFVF_DIFFUSE);
        }
    }

    // Resets the device to the size of the window, false while it is lost.
    fn reset(&mut self) -> bool {
        let (width, height) = client_size(self.window);
        if width == 0 || height == 0 {
            return false;
        }
        self.params.BackBufferWidth = width;
        self.params.BackBufferHeight = height;
        // SAFETY: The device is alive, it has no resources of the default pool.
        let result = unsafe { ((*self.device.vtbl).Reset)(self.device.as_ptr(), &mut self.params) };
        if result < 0 {
            return false;
        }
        self.set_states();
        true
    }

    pub(crate) fn resize(&mut self) {
        self.reset();
    }

    pub(crate) fn render(&mut self, vertices: &[f32]) -> bool {
        let device = self.device.as_ptr();
        // SAFETY: The device is alive.
        let vtbl = unsafe { &*(*device).vtbl };
        // A lost device, while the screen is locked or its mode changes, draws again once it
        // can be reset.
        // SAFETY: The device is alive.
        match unsafe { (vtbl.TestCooperativeLevel)(device) } {
            0 => {}
            D3DERR_DEVICENOTRESET => {
                if !self.reset() {
                    return true;
                }
            }
            _ => return true,
        }

        self.vertices.clear();
        self.vertices.extend(vertices.as_chunks::<7>().0.iter().map(
            |&[x, y, z, red, green, blue, alpha]| Vertex {
                position: [x, y, z],
                color: argb([red, green, blue, alpha]),
            },
        ));
        // SAFETY: The device is alive, the vertices outlive the draw calls that copy them.
        unsafe {
            (vtbl.Clear)(
                device,
                0,
                null(),
                D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER,
                0xff00_0000 | BACKGROUND_COLOR,
                1.0,
                0,
            );
            if (vtbl.BeginScene)(device) >= 0 {
                for triangles in self.vertices.chunks(DRAW_TRIANGLES * 3) {
                    (vtbl.DrawPrimitiveUP)(
                        device,
                        D3DPT_TRIANGLELIST,
                        (triangles.len() / 3) as u32,
                        triangles.as_ptr().cast(),
                        size_of::<Vertex>() as u32,
                    );
                }
                (vtbl.EndScene)(device);
            }
            (vtbl.Present)(device, null(), null(), null_mut(), null());
        }
        true
    }
}

// The size of the client area of a window in pixels.
fn client_size(window: HWND) -> (u32, u32) {
    let mut rect = RECT::default();
    // SAFETY: The window is alive, the rectangle outlives the call.
    unsafe { GetClientRect(window, &mut rect) };
    (
        (rect.right - rect.left).max(0) as u32,
        (rect.bottom - rect.top).max(0) as u32,
    )
}

// A color of four floats from 0 to 1 as a D3DCOLOR.
fn argb([red, green, blue, alpha]: [f32; 4]) -> u32 {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    (byte(alpha) << 24) | (byte(red) << 16) | (byte(green) << 8) | byte(blue)
}
