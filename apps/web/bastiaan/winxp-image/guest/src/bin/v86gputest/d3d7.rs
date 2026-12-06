/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Direct3D 7 cases: a device on a DirectDraw surface in video memory with an attached Z
//! buffer, which DirectX 7's DrawPrimitives2 renders into, read back through DirectDraw locks.

use std::ffi::c_void;
use std::ptr;

use v86::win32::*;

use crate::d3d::*;
use crate::ddraw::{DirectDrawCreateEx, IID_IDIRECTDRAW7, Object, PixelFormat, SurfaceDesc2};
use crate::{Report, create_window, destroy_window, settle};

const DDSCL_NORMAL: u32 = 0x8;
const DDSD_CAPS: u32 = 0x1;
const DDSD_HEIGHT: u32 = 0x2;
const DDSD_WIDTH: u32 = 0x4;
const DDSD_PIXELFORMAT: u32 = 0x1000;
const DDSCAPS_TEXTURE: u32 = 0x1000;
const DDSCAPS_3DDEVICE: u32 = 0x2000;
const DDSCAPS_VIDEOMEMORY: u32 = 0x4000;
const DDSCAPS_OFFSCREENPLAIN: u32 = 0x40;
const DDSCAPS_ZBUFFER: u32 = 0x2_0000;
const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_RGB: u32 = 0x40;
const DDPF_ZBUFFER: u32 = 0x400;
const DDLOCK_WAIT: u32 = 0x1;
const DDLOCK_READONLY: u32 = 0x10;
const DDLOCK_DONOTWAIT: u32 = 0x4000;
const DDERR_WASSTILLDRAWING: i32 = 0x8876_021c_u32 as i32;
const DDCKEY_SRCBLT: u32 = 0x8;
const D3DPT_TRIANGLEFAN: u32 = 6;
const D3DTRANSFORMSTATE_WORLD: u32 = 1;
const D3DTRANSFORMSTATE_VIEW: u32 = 2;
const D3DTRANSFORMSTATE_PROJECTION: u32 = 3;
const RS_COLORKEYENABLE: u32 = 41;
const RS_WRAP0: u32 = 128;
const WRAP_U: u32 = 1;
const TSS_ADDRESSU: u32 = 13;
const ADDRESS_CLAMP: u32 = 3;

const IID_IDIRECT3D7: GUID = GUID(
    0xf504_9e77,
    0x4861,
    0x11d2,
    [0xa4, 0x07, 0x00, 0xa0, 0xc9, 0x06, 0x29, 0xa8],
);
const IID_IDIRECT3D_TNL_HAL_DEVICE: GUID = GUID(
    0xf504_9e78,
    0x4861,
    0x11d2,
    [0xa4, 0x07, 0x00, 0xa0, 0xc9, 0x06, 0x29, 0xa8],
);

// The methods of IDirectDraw7, IDirectDrawSurface7, IDirect3D7 and IDirect3DDevice7
const DD_CREATE_SURFACE: usize = 6;
const DD_SET_COOPERATIVE_LEVEL: usize = 20;
const SURFACE_ADD_ATTACHED_SURFACE: usize = 3;
const SURFACE_LOCK: usize = 25;
const SURFACE_SET_COLOR_KEY: usize = 29;
const SURFACE_UNLOCK: usize = 32;
const D3D_CREATE_DEVICE: usize = 4;
const DEVICE_BEGIN_SCENE: usize = 5;
const DEVICE_END_SCENE: usize = 6;
const DEVICE_CLEAR: usize = 10;
const DEVICE_SET_TRANSFORM: usize = 11;
const DEVICE_SET_VIEWPORT: usize = 13;
const DEVICE_SET_MATERIAL: usize = 16;
const DEVICE_SET_LIGHT: usize = 18;
const DEVICE_SET_RENDER_STATE: usize = 20;
const DEVICE_DRAW_PRIMITIVE: usize = 25;
const DEVICE_SET_TEXTURE: usize = 35;
const DEVICE_SET_TEXTURE_STAGE_STATE: usize = 37;
const DEVICE_LIGHT_ENABLE: usize = 44;

struct Test {
    dd: *mut Object,
    target: *mut Object,
    zbuffer: *mut Object,
    d3d: *mut Object,
    device: *mut Object,
    texture: *mut Object,
    bpp: u32,
}

/// A surface of the description
///
/// # Safety
///
/// The DirectDraw object is alive.
pub(crate) unsafe fn surface(dd: *mut Object, desc: &mut SurfaceDesc2) -> *mut Object {
    let mut surface = ptr::null_mut();
    desc.size = size_of::<SurfaceDesc2>() as u32;
    // SAFETY: A method of the DirectDraw object
    unsafe {
        call!(
            dd,
            DD_CREATE_SURFACE,
            (*mut SurfaceDesc2, *mut *mut Object, *mut c_void),
            desc,
            &mut surface,
            ptr::null_mut()
        );
    }
    surface
}

/// Locks a surface, passes its first byte and pitch, and unlocks it again
///
/// # Safety
///
/// The surface is alive.
pub(crate) unsafe fn locked<T>(
    surface: *mut Object,
    flags: u32,
    with: impl FnOnce(*mut u8, usize) -> T,
) -> Option<T> {
    let mut desc = SurfaceDesc2 {
        size: size_of::<SurfaceDesc2>() as u32,
        ..SurfaceDesc2::default()
    };
    // SAFETY: Methods of the surface, its memory is ours while it is locked
    unsafe {
        let result = call!(
            surface,
            SURFACE_LOCK,
            (*const c_void, *mut SurfaceDesc2, u32, *mut c_void),
            ptr::null(),
            &mut desc,
            DDLOCK_WAIT | flags,
            ptr::null_mut()
        );
        if result != 0 {
            return None;
        }
        let out = with(desc.surface as *mut u8, desc.pitch as usize);
        call!(surface, SURFACE_UNLOCK, (*const c_void), ptr::null());
        Some(out)
    }
}

/// Reads pixels of a render target at 16 (565) or 32 bpp and compares them with colors, every
/// difference beyond the tolerance per channel in the error
///
/// # Safety
///
/// The target is alive.
pub(crate) unsafe fn compare(
    target: *mut Object,
    bpp: u32,
    expected: &[(u32, u32, u32)],
    tolerance: u32,
) -> Result<(), String> {
    // SAFETY: The points lie within the locked target
    let pixels = unsafe {
        locked(target, DDLOCK_READONLY, |bits, pitch| {
            expected
                .iter()
                .map(|&(x, y, _)| {
                    let row = bits.add(y as usize * pitch);
                    if bpp == 16 {
                        let value =
                            u32::from(row.add(x as usize * 2).cast::<u16>().read_unaligned());
                        let expand =
                            |part: u32, bits: u32| (part << (8 - bits)) | (part >> (2 * bits - 8));
                        (expand(value >> 11, 5) << 16)
                            | (expand((value >> 5) & 63, 6) << 8)
                            | expand(value & 31, 5)
                    } else {
                        row.add(x as usize * 4).cast::<u32>().read_unaligned() & 0xFF_FFFF
                    }
                })
                .collect::<Vec<_>>()
        })
    }
    .ok_or_else(|| "Lock failed".to_string())?;
    let wrong = expected
        .iter()
        .zip(pixels)
        .filter(|&(&(_, _, want), got)| {
            ![16, 8, 0]
                .iter()
                .all(|shift| ((got >> shift) & 0xFF).abs_diff((want >> shift) & 0xFF) <= tolerance)
        })
        .map(|(&(x, y, want), got)| format!("pixel {x},{y} is {got:06x}, expected {want:06x}"))
        .collect::<Vec<_>>();
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join(", "))
    }
}

impl Test {
    /// # Safety
    ///
    /// The device is alive.
    unsafe fn rs(&self, state: u32, value: u32) {
        // SAFETY: A method of the device
        unsafe {
            call!(
                self.device,
                DEVICE_SET_RENDER_STATE,
                (u32, u32),
                state,
                value
            )
        };
    }

    /// # Safety
    ///
    /// The device is alive.
    unsafe fn tss(&self, stage: u32, state: u32, value: u32) {
        // SAFETY: A method of the device
        unsafe {
            call!(
                self.device,
                DEVICE_SET_TEXTURE_STAGE_STATE,
                (u32, u32, u32),
                stage,
                state,
                value
            )
        };
    }

    /// # Safety
    ///
    /// The device and texture are alive.
    unsafe fn bind_texture(&self) {
        // SAFETY: Methods of the device with its live texture
        unsafe {
            call!(
                self.device,
                DEVICE_SET_TEXTURE,
                (u32, *mut Object),
                0,
                self.texture
            );
            self.tss(0, TSS_COLORARG1, TA_TEXTURE);
        }
    }

    /// # Safety
    ///
    /// The device is alive.
    unsafe fn draw<V>(&self, primitive: u32, fvf: u32, vertices: &[V]) {
        // SAFETY: A method of the device, the vertices live through the call
        unsafe {
            call!(
                self.device,
                DEVICE_DRAW_PRIMITIVE,
                (u32, u32, *const c_void, u32, u32),
                primitive,
                fvf,
                vertices.as_ptr().cast(),
                vertices.len() as u32,
                0
            );
        }
    }

    /// Clears, draws a case and checks pixels of the target against colors
    ///
    /// # Safety
    ///
    /// The device is alive.
    unsafe fn case(
        &self,
        report: &mut Report,
        name: &str,
        draw: impl FnOnce(&Self),
        expected: &[(u32, u32, u32)],
    ) {
        // SAFETY: Methods of the device and its target
        let result = unsafe {
            for (state, value) in [
                (RS_ZENABLE, 1),
                (RS_CULLMODE, 1),
                (RS_LIGHTING, 0),
                (RS_COLORKEYENABLE, 0),
                (RS_COLORVERTEX, 1),
                (RS_WRAP0, 0),
            ] {
                self.rs(state, value);
            }
            call!(
                self.device,
                DEVICE_SET_TEXTURE,
                (u32, *mut Object),
                0,
                ptr::null_mut()
            );
            self.tss(0, TSS_COLOROP, TOP_SELECTARG1);
            self.tss(0, TSS_COLORARG1, TA_DIFFUSE);
            self.tss(0, TSS_ALPHAOP, TOP_SELECTARG1);
            self.tss(0, TSS_ALPHAARG1, TA_DIFFUSE);
            for kind in [
                D3DTRANSFORMSTATE_WORLD,
                D3DTRANSFORMSTATE_VIEW,
                D3DTRANSFORMSTATE_PROJECTION,
            ] {
                call!(
                    self.device,
                    DEVICE_SET_TRANSFORM,
                    (u32, *const f32),
                    kind,
                    identity().as_ptr()
                );
            }
            call!(
                self.device,
                DEVICE_CLEAR,
                (u32, *const c_void, u32, u32, f32, u32),
                0,
                ptr::null(),
                D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER,
                BACKGROUND,
                1.0,
                0
            );
            call!(self.device, DEVICE_BEGIN_SCENE, ());
            draw(self);
            call!(self.device, DEVICE_END_SCENE, ());
            let tolerance = if self.bpp == 16 { 10 } else { 4 };
            compare(self.target, self.bpp, expected, tolerance)
        };
        report.check(&format!("{} bpp Direct3D 7 {name}", self.bpp), result);
    }
}

/// A 2x2 texture in video memory, red, green, blue and white, with blue as its color key
///
/// # Safety
///
/// The DirectDraw object is alive.
unsafe fn texture(dd: *mut Object) -> *mut Object {
    let mut desc = SurfaceDesc2 {
        flags: DDSD_CAPS | DDSD_WIDTH | DDSD_HEIGHT | DDSD_PIXELFORMAT,
        width: 2,
        height: 2,
        pixel_format: PixelFormat {
            size: size_of::<PixelFormat>() as u32,
            flags: DDPF_RGB | DDPF_ALPHAPIXELS,
            bits: 32,
            red: 0xFF_0000,
            green: 0xFF00,
            blue: 0xFF,
            alpha: 0xFF00_0000,
            ..PixelFormat::default()
        },
        caps: [DDSCAPS_TEXTURE | DDSCAPS_VIDEOMEMORY, 0, 0, 0],
        ..SurfaceDesc2::default()
    };
    // SAFETY: Methods of the DirectDraw object and the new texture
    unsafe {
        let texture = surface(dd, &mut desc);
        if texture.is_null() {
            return texture;
        }
        locked(texture, 0, |bits, pitch| {
            for (i, color) in [0xFFFF_0000_u32, 0xFF00_FF00, 0xFF00_00FF, 0xFFFF_FFFF]
                .into_iter()
                .enumerate()
            {
                bits.add((i / 2) * pitch + (i % 2) * 4)
                    .cast::<u32>()
                    .write_unaligned(color);
            }
        });
        let key = [0xFF00_00FF_u32, 0xFF00_00FF];
        call!(
            texture,
            SURFACE_SET_COLOR_KEY,
            (u32, *const u32),
            DDCKEY_SRCBLT,
            key.as_ptr()
        );
        texture
    }
}

/// # Safety
///
/// The window is ours.
unsafe fn open(hwnd: HWND, bpp: u32) -> Result<Test, String> {
    // SAFETY: COM calls on objects created here, released by close
    unsafe {
        let mut test = Test {
            dd: ptr::null_mut(),
            target: ptr::null_mut(),
            zbuffer: ptr::null_mut(),
            d3d: ptr::null_mut(),
            device: ptr::null_mut(),
            texture: ptr::null_mut(),
            bpp,
        };
        if DirectDrawCreateEx(
            ptr::null(),
            &mut test.dd,
            &IID_IDIRECTDRAW7,
            ptr::null_mut(),
        ) != 0
        {
            return Err("DirectDrawCreateEx failed".into());
        }
        call!(
            test.dd,
            DD_SET_COOPERATIVE_LEVEL,
            (HWND, u32),
            hwnd,
            DDSCL_NORMAL
        );
        let mut target = SurfaceDesc2 {
            flags: DDSD_CAPS | DDSD_WIDTH | DDSD_HEIGHT,
            width: SIZE,
            height: SIZE,
            caps: [
                DDSCAPS_OFFSCREENPLAIN | DDSCAPS_3DDEVICE | DDSCAPS_VIDEOMEMORY,
                0,
                0,
                0,
            ],
            ..SurfaceDesc2::default()
        };
        test.target = surface(test.dd, &mut target);
        let mut zbuffer = SurfaceDesc2 {
            flags: DDSD_CAPS | DDSD_WIDTH | DDSD_HEIGHT | DDSD_PIXELFORMAT,
            width: SIZE,
            height: SIZE,
            pixel_format: PixelFormat {
                size: size_of::<PixelFormat>() as u32,
                flags: DDPF_ZBUFFER,
                bits: 16,
                green: 0xFFFF,
                ..PixelFormat::default()
            },
            caps: [DDSCAPS_ZBUFFER | DDSCAPS_VIDEOMEMORY, 0, 0, 0],
            ..SurfaceDesc2::default()
        };
        test.zbuffer = surface(test.dd, &mut zbuffer);
        if test.target.is_null() || test.zbuffer.is_null() {
            close(&test);
            return Err("CreateSurface failed".into());
        }
        call!(
            test.target,
            SURFACE_ADD_ATTACHED_SURFACE,
            (*mut Object),
            test.zbuffer
        );
        call!(
            test.dd,
            0,
            (*const GUID, *mut *mut Object),
            &IID_IDIRECT3D7,
            &mut test.d3d
        );
        if !test.d3d.is_null() {
            call!(
                test.d3d,
                D3D_CREATE_DEVICE,
                (*const GUID, *mut Object, *mut *mut Object),
                &IID_IDIRECT3D_TNL_HAL_DEVICE,
                test.target,
                &mut test.device
            );
        }
        if test.device.is_null() {
            close(&test);
            return Err("CreateDevice failed".into());
        }
        let viewport: [u32; 6] = [0, 0, SIZE, SIZE, 0, 1.0_f32.to_bits()];
        call!(
            test.device,
            DEVICE_SET_VIEWPORT,
            (*const u32),
            viewport.as_ptr()
        );
        test.texture = texture(test.dd);
        Ok(test)
    }
}

/// # Safety
///
/// The test's objects are alive.
unsafe fn close(test: &Test) {
    // SAFETY: Released once, children before what made them
    unsafe {
        for object in [
            test.texture,
            test.device,
            test.d3d,
            test.zbuffer,
            test.target,
            test.dd,
        ] {
            Object::release(object);
        }
    }
}

/// # Safety
///
/// The device is alive.
unsafe fn cases(report: &mut Report, test: &Test) {
    let s = SIZE as f32;
    // SAFETY: Each case uses the test's device
    unsafe {
        test.case(report, "clear", |_| {}, &[(10, 10, BACKGROUND)]);
        call!(
            test.device,
            DEVICE_CLEAR,
            (u32, *const c_void, u32, u32, f32, u32),
            0,
            ptr::null(),
            D3DCLEAR_TARGET,
            0xff00_ff00,
            1.0,
            0
        );
        report.line("HOLD-READBACK");
        let mut desc = SurfaceDesc2 {
            size: size_of::<SurfaceDesc2>() as u32,
            ..SurfaceDesc2::default()
        };
        let status = call!(
            test.target,
            SURFACE_LOCK,
            (*const c_void, *mut SurfaceDesc2, u32, *mut c_void),
            ptr::null(),
            &mut desc,
            DDLOCK_DONOTWAIT | DDLOCK_READONLY,
            ptr::null_mut()
        );
        report.line("RELEASE-READBACK");
        if status == 0 {
            call!(test.target, SURFACE_UNLOCK, (*const c_void), ptr::null());
        }
        let result = if status == DDERR_WASSTILLDRAWING {
            compare(test.target, test.bpp, &[(10, 10, 0x00ff00)], 4)
        } else {
            Err(format!("busy Lock returned {status:#x}"))
        };
        report.check(
            &format!("{} bpp DirectDraw nonblocking lock", test.bpp),
            result,
        );
        test.case(
            report,
            "pretransformed fan",
            |t| {
                let q = quad(16.0, 16.0, 48.0, 48.0, 0.5, 0xFFFF_0000);
                // The runtime sends fans of vertices of its own inline, as TRIANGLEFAN_IMM
                t.draw(D3DPT_TRIANGLEFAN, SCREEN_FVF, &[q[0], q[1], q[4], q[2]]);
            },
            &[(32, 32, 0xFF_0000), (8, 8, BACKGROUND)],
        );
        test.case(
            report,
            "depth test",
            |t| {
                t.draw(
                    D3DPT_TRIANGLELIST,
                    SCREEN_FVF,
                    &quad(8.0, 8.0, 56.0, 56.0, 0.3, 0xFF00_FF00),
                );
                t.draw(
                    D3DPT_TRIANGLELIST,
                    SCREEN_FVF,
                    &quad(8.0, 8.0, 56.0, 56.0, 0.6, 0xFF00_00FF),
                );
            },
            &[(32, 32, 0x00_FF00)],
        );
        test.case(
            report,
            "lighting",
            |t| {
                t.rs(RS_LIGHTING, 1);
                t.rs(RS_COLORVERTEX, 0);
                let material: [f32; 17] = [
                    1.0, 0.5, 0.25, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0,
                ];
                call!(
                    t.device,
                    DEVICE_SET_MATERIAL,
                    (*const f32),
                    material.as_ptr()
                );
                let light = Light {
                    kind: LIGHT_DIRECTIONAL,
                    diffuse: [1.0; 4],
                    direction: [0.0, 0.0, 1.0],
                    range: 1000.0,
                    ..Light::default()
                };
                call!(t.device, DEVICE_SET_LIGHT, (u32, *const Light), 0, &light);
                call!(t.device, DEVICE_LIGHT_ENABLE, (u32, BOOL), 0, 1);
                let vertices: [World; 6] = world_quad(-1.0, -1.0, 1.0, 1.0, 0xFF00_0000);
                t.draw(D3DPT_TRIANGLELIST, WORLD_FVF, &vertices);
            },
            &[(32, 32, 0xFF_8040)],
        );
        test.case(
            report,
            "texture with a color key",
            |t| {
                t.bind_texture();
                t.rs(RS_COLORKEYENABLE, 1);
                let q: [Screen; 6] = quad(0.0, 0.0, s, s, 0.5, 0xFFFF_FFFF);
                t.draw(D3DPT_TRIANGLELIST, SCREEN_FVF, &q);
            },
            &[
                (16, 16, 0xFF_0000),
                (48, 16, 0x00_FF00),
                (16, 48, BACKGROUND),
                (48, 48, 0xFF_FFFF),
            ],
        );
        test.case(
            report,
            "texture wrapping across the U seam",
            |t| {
                t.bind_texture();
                t.rs(RS_WRAP0, WRAP_U);
                t.tss(0, TSS_ADDRESSU, ADDRESS_CLAMP);
                let vertices = quad(0.0, 0.0, s, s, 0.5, 0xFFFF_FFFF).map(|mut vertex| {
                    vertex.u = 0.875 - vertex.u * 0.75;
                    vertex.v = 0.25;
                    vertex
                });
                t.draw(D3DPT_TRIANGLELIST, SCREEN_FVF, &vertices);
            },
            &[(16, 16, 0x00_FF00), (48, 48, 0xFF_0000)],
        );
    }
}

pub fn run(report: &mut Report, bpp: u32) {
    let hwnd = create_window(SIZE as i32, SIZE as i32);
    settle();
    // SAFETY: The window is ours, the test's objects live until close
    match unsafe { open(hwnd, bpp) } {
        // SAFETY: The device lives until close
        Ok(test) => unsafe {
            if test.texture.is_null() {
                report.check(
                    &format!("{bpp} bpp Direct3D 7 texture"),
                    Err("CreateSurface failed".into()),
                );
            }
            cases(report, &test);
            close(&test);
        },
        Err(error) => report.check(&format!("{bpp} bpp Direct3D 7 device"), Err(error)),
    }
    // SAFETY: The test's own window
    unsafe { destroy_window(hwnd) };
    settle();
}
