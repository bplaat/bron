/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Direct3D 8 cases with the fixed function pipeline: each draws into the lockable back buffer
//! of a small window and reads its pixels back through a lock, at the desktop's 32 and 16 bpp. The
//! last one presents, and the page checks the shown picture, like it does for a maximized window.
//! The device runs the cases Direct3D 9 shares with 8 too, through the methods of [`Api`].

use std::ffi::c_void;
use std::ptr;

use v86::win32::*;

use crate::d3d::*;
use crate::ddraw::Object;
use crate::{Report, create_window, destroy_window, set_mode, settle};

const D3DADAPTER_DEFAULT: u32 = 0;
const D3DDEVTYPE_HAL: u32 = 1;
const D3DCREATE_FPU_PRESERVE: u32 = 0x2;
const D3DCREATE_HARDWARE_VERTEXPROCESSING: u32 = 0x40;
const D3DSWAPEFFECT_DISCARD: u32 = 1;
const D3DPRESENTFLAG_LOCKABLE_BACKBUFFER: u32 = 0x1;
const D3DFMT_A8R8G8B8: u32 = 21;
const D3DFMT_X8R8G8B8: u32 = 22;
const D3DFMT_R5G6B5: u32 = 23;
const D3DFMT_D24S8: u32 = 75;
const D3DFMT_D16: u32 = 80;
const D3DPOOL_MANAGED: u32 = 1;
const D3DLOCK_READONLY: u32 = 0x10;
const D3DCLEAR_STENCIL: u32 = 0x4;
const D3DTS_VIEW: u32 = 2;
const D3DTS_PROJECTION: u32 = 3;
const D3DTS_WORLD: u32 = 256;

const RS_ZWRITEENABLE: u32 = 14;
const RS_ALPHATESTENABLE: u32 = 15;
const RS_SRCBLEND: u32 = 19;
const RS_DESTBLEND: u32 = 20;
const RS_ZFUNC: u32 = 23;
const RS_ALPHAREF: u32 = 24;
const RS_ALPHAFUNC: u32 = 25;
const RS_ALPHABLENDENABLE: u32 = 27;
const RS_FOGENABLE: u32 = 28;
const RS_FOGCOLOR: u32 = 34;
const RS_FOGTABLEMODE: u32 = 35;
const RS_FOGSTART: u32 = 36;
const RS_FOGEND: u32 = 37;
const RS_STENCILENABLE: u32 = 52;
const RS_STENCILPASS: u32 = 55;
const RS_STENCILFUNC: u32 = 56;
const RS_STENCILREF: u32 = 57;
const RS_TEXTUREFACTOR: u32 = 60;
const RS_AMBIENT: u32 = 139;

const TSS_COLORARG2: u32 = 3;
const TSS_ALPHAARG2: u32 = 6;
const TSS_TEXCOORDINDEX: u32 = 11;
const TSS_MAGFILTER: u32 = 16;
const TSS_MINFILTER: u32 = 17;
const SAMP_MAGFILTER: u32 = 5;
const SAMP_MINFILTER: u32 = 6;
const TEXF_POINT: u32 = 1;
const TOP_DISABLE: u32 = 1;
const TOP_MODULATE: u32 = 4;
const TOP_ADD: u32 = 7;
const TA_CURRENT: u32 = 1;
const TA_TFACTOR: u32 = 3;
const CULL_NONE: u32 = 1;
const CULL_CCW: u32 = 3;
const CMP_EQUAL: u32 = 3;
const CMP_LESSEQUAL: u32 = 4;
const CMP_GREATER: u32 = 5;
const CMP_ALWAYS: u32 = 8;
const STENCILOP_KEEP: u32 = 1;
const STENCILOP_REPLACE: u32 = 3;
const BLEND_SRCALPHA: u32 = 5;
const BLEND_INVSRCALPHA: u32 = 6;
const FOG_LINEAR: u32 = 3;

// The methods of IDirect3DDevice8 in d3d8.h that only the Direct3D 8 cases use, EIGHT has the others
const DEVICE_MULTIPLY_TRANSFORM: usize = 39;
const DEVICE_BEGIN_STATE_BLOCK: usize = 52;
const DEVICE_END_STATE_BLOCK: usize = 53;
const DEVICE_APPLY_STATE_BLOCK: usize = 54;
const DEVICE_DELETE_STATE_BLOCK: usize = 56;
const DEVICE_CREATE_CUBE_TEXTURE: usize = 22;
const DEVICE_CREATE_VERTEX_BUFFER: usize = 23;
const DEVICE_CREATE_INDEX_BUFFER: usize = 24;
const DEVICE_DRAW_PRIMITIVE: usize = 70;
const DEVICE_DRAW_INDEXED_PRIMITIVE: usize = 71;
const DEVICE_CREATE_VERTEX_SHADER: usize = 75;
const DEVICE_SET_VERTEX_SHADER: usize = 76;
const DEVICE_DELETE_VERTEX_SHADER: usize = 78;
const DEVICE_SET_STREAM_SOURCE: usize = 83;
const DEVICE_SET_INDICES: usize = 85;
// IDirect3DVertexBuffer8 and IDirect3DIndexBuffer8
const BUFFER_LOCK: usize = 11;
const BUFFER_UNLOCK: usize = 12;
// IDirect3DCubeTexture8's LockRect and UnlockRect take the face first
const CUBE_LOCK_RECT: usize = 16;
const CUBE_UNLOCK_RECT: usize = 17;

const D3DFMT_INDEX32: u32 = 102;
const D3DPOOL_DEFAULT: u32 = 0;
const D3DUSAGE_WRITEONLY: u32 = 0x8;
const D3DPT_POINTLIST: u32 = 1;
const D3DFVF_XYZB1: u32 = 0x6;
const D3DFVF_TEXCOORDSIZE3_0: u32 = 1 << 16;
const RS_VERTEXBLEND: u32 = 151;
const RS_POINTSIZE: u32 = 154;
const RS_POINTSPRITEENABLE: u32 = 156;
const RS_COLORWRITEENABLE: u32 = 168;
const RS_TWEENFACTOR: u32 = 170;
const RS_BLENDOP: u32 = 171;
const TSS_COLORARG0: u32 = 26;
const TSS_RESULTARG: u32 = 28;
const TOP_MULTIPLYADD: u32 = 25;
const TA_TEMP: u32 = 5;
const BLEND_ONE: u32 = 2;
const BLENDOP_MAX: u32 = 5;
const VBF_1WEIGHTS: u32 = 1;
const VBF_TWEENING: u32 = 255;
const D3DTS_WORLD1: u32 = 257;

/// D3DVSD tokens of a fixed function declaration
const fn vsd_stream(stream: u32) -> u32 {
    (1 << 29) | stream
}
const fn vsd_reg(register: u32, kind: u32) -> u32 {
    (2 << 29) | (kind << 16) | register
}
const VSD_END: u32 = 0xFFFF_FFFF;
const VSDE_POSITION: u32 = 0;
const VSDE_DIFFUSE: u32 = 5;
const VSDE_POSITION2: u32 = 15;
const VSDT_FLOAT3: u32 = 2;
const VSDT_D3DCOLOR: u32 = 4;

#[link(name = "d3d8")]
unsafe extern "system" {
    fn Direct3DCreate8(version: u32) -> *mut Object;
}

/// What Direct3D 8 and 9 do differently in the cases they share: the creation and the numbers of
/// the methods, the extra arguments of Direct3D 9 go by `version`
pub(crate) struct Api {
    pub(crate) version: u32,
    pub(crate) create: unsafe extern "system" fn(u32) -> *mut Object,
    pub(crate) sdk_version: u32,
    pub(crate) create_device: usize,
    pub(crate) present: usize,
    pub(crate) get_back_buffer: usize,
    pub(crate) create_texture: usize,
    pub(crate) begin_scene: usize,
    pub(crate) end_scene: usize,
    pub(crate) clear: usize,
    pub(crate) set_transform: usize,
    pub(crate) set_material: usize,
    pub(crate) set_light: usize,
    pub(crate) light_enable: usize,
    pub(crate) set_render_state: usize,
    pub(crate) set_texture: usize,
    pub(crate) set_texture_stage_state: usize,
    /// SetVertexShader with a flexible vertex format in Direct3D 8, SetFVF in 9
    pub(crate) set_fvf: usize,
    pub(crate) draw_primitive_up: usize,
    /// Direct3D 9's, which has the filters Direct3D 8 keeps in the texture stage states
    pub(crate) set_sampler_state: Option<usize>,
    pub(crate) surface_lock_rect: usize,
    pub(crate) surface_unlock_rect: usize,
    pub(crate) texture_lock_rect: usize,
    pub(crate) texture_unlock_rect: usize,
}

impl Api {
    fn nine(&self) -> bool {
        self.version == 9
    }
}

/// The methods of IDirect3D8, IDirect3DDevice8, IDirect3DSurface8 and IDirect3DTexture8 in d3d8.h
const EIGHT: Api = Api {
    version: 8,
    create: Direct3DCreate8,
    sdk_version: 220,
    create_device: 15,
    present: 15,
    get_back_buffer: 16,
    create_texture: 20,
    begin_scene: 34,
    end_scene: 35,
    clear: 36,
    set_transform: 37,
    set_material: 42,
    set_light: 44,
    light_enable: 46,
    set_render_state: 50,
    set_texture: 61,
    set_texture_stage_state: 63,
    set_fvf: DEVICE_SET_VERTEX_SHADER,
    draw_primitive_up: 72,
    set_sampler_state: None,
    surface_lock_rect: 9,
    surface_unlock_rect: 10,
    texture_lock_rect: 16,
    texture_unlock_rect: 17,
};

/// D3DPRESENT_PARAMETERS, `Q` is 1 in Direct3D 9, which adds the multisample quality
#[repr(C)]
struct PresentParameters<const Q: usize> {
    width: u32,
    height: u32,
    format: u32,
    back_buffer_count: u32,
    multi_sample: u32,
    multi_sample_quality: [u32; Q],
    swap_effect: u32,
    window: HWND,
    windowed: BOOL,
    auto_depth_stencil: BOOL,
    depth_stencil_format: u32,
    flags: u32,
    refresh_rate: u32,
    presentation_interval: u32,
}

impl<const Q: usize> PresentParameters<Q> {
    /// A lockable back buffer of the desktop's depth with a depth buffer, in a window
    fn new(hwnd: HWND, bpp: u32, width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            format: if bpp == 16 {
                D3DFMT_R5G6B5
            } else {
                D3DFMT_X8R8G8B8
            },
            back_buffer_count: 1,
            multi_sample: 0,
            multi_sample_quality: [0; Q],
            swap_effect: D3DSWAPEFFECT_DISCARD,
            window: hwnd,
            windowed: 1,
            auto_depth_stencil: 1,
            // Direct3D 8 pairs 16 bpp back buffers with 16 bit depth only
            depth_stencil_format: if bpp == 16 { D3DFMT_D16 } else { D3DFMT_D24S8 },
            flags: D3DPRESENTFLAG_LOCKABLE_BACKBUFFER,
            refresh_rate: 0,
            presentation_interval: 0,
        }
    }
}

#[repr(C)]
pub(crate) struct LockedRect {
    pub(crate) pitch: i32,
    pub(crate) bits: *mut u8,
}

pub(crate) struct Test {
    pub(crate) api: &'static Api,
    d3d: *mut Object,
    pub(crate) device: *mut Object,
    pub(crate) texture: *mut Object,
    pub(crate) bpp: u32,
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
                self.api.set_render_state,
                (u32, u32),
                state,
                value
            )
        };
    }

    /// # Safety
    ///
    /// The device is alive.
    pub(crate) unsafe fn tss(&self, stage: u32, state: u32, value: u32) {
        // SAFETY: A method of the device
        unsafe {
            call!(
                self.device,
                self.api.set_texture_stage_state,
                (u32, u32, u32),
                stage,
                state,
                value
            )
        };
    }

    /// # Safety
    ///
    /// The device is alive.
    unsafe fn transform(&self, kind: u32, matrix: &[f32; 16]) {
        // SAFETY: A method of the device
        unsafe {
            call!(
                self.device,
                self.api.set_transform,
                (u32, *const f32),
                kind,
                matrix.as_ptr()
            )
        };
    }

    /// Texture stage 0's texture
    ///
    /// # Safety
    ///
    /// The device is alive.
    pub(crate) unsafe fn set_texture(&self, texture: *mut Object) {
        // SAFETY: The caller's device
        unsafe { self.set_texture_at(0, texture) };
    }

    /// # Safety
    ///
    /// The device and any bound texture are alive.
    unsafe fn set_texture_at(&self, stage: u32, texture: *mut Object) {
        // SAFETY: A method of the device
        unsafe {
            call!(
                self.device,
                self.api.set_texture,
                (u32, *mut Object),
                stage,
                texture
            )
        };
    }

    /// The magnification and minification filter of stage 0, sampler states in Direct3D 9
    ///
    /// # Safety
    ///
    /// The device is alive.
    pub(crate) unsafe fn filter(&self, filter: u32) {
        // SAFETY: Methods of the device
        unsafe {
            if let Some(set_sampler_state) = self.api.set_sampler_state {
                for state in [SAMP_MAGFILTER, SAMP_MINFILTER] {
                    call!(
                        self.device,
                        set_sampler_state,
                        (u32, u32, u32),
                        0,
                        state,
                        filter
                    );
                }
            } else {
                self.tss(0, TSS_MAGFILTER, filter);
                self.tss(0, TSS_MINFILTER, filter);
            }
        }
    }

    /// # Safety
    ///
    /// The device is alive.
    pub(crate) unsafe fn draw<V>(&self, fvf: u32, vertices: &[V]) {
        // SAFETY: Methods of the device, the vertices live through the call
        unsafe {
            call!(self.device, self.api.set_fvf, (u32), fvf);
            call!(
                self.device,
                self.api.draw_primitive_up,
                (u32, u32, *const c_void, u32),
                D3DPT_TRIANGLELIST,
                (vertices.len() / 3) as u32,
                vertices.as_ptr().cast(),
                size_of::<V>() as u32
            );
        }
    }

    /// The fixed function defaults the cases start from: untextured, unlit, without blending
    ///
    /// # Safety
    ///
    /// The device is alive.
    unsafe fn reset(&self) {
        // SAFETY: Methods of the device
        unsafe {
            for (state, value) in [
                (RS_ZENABLE, 1),
                (RS_ZWRITEENABLE, 1),
                (RS_ZFUNC, CMP_LESSEQUAL),
                (RS_CULLMODE, CULL_NONE),
                (RS_LIGHTING, 0),
                (RS_ALPHABLENDENABLE, 0),
                (RS_ALPHATESTENABLE, 0),
                (RS_FOGENABLE, 0),
                (RS_STENCILENABLE, 0),
                (RS_COLORVERTEX, 1),
                (RS_AMBIENT, 0),
            ] {
                self.rs(state, value);
            }
            self.set_texture(ptr::null_mut());
            for (stage, state, value) in [
                (0, TSS_COLOROP, TOP_SELECTARG1),
                (0, TSS_COLORARG1, TA_DIFFUSE),
                (0, TSS_ALPHAOP, TOP_SELECTARG1),
                (0, TSS_ALPHAARG1, TA_DIFFUSE),
                (1, TSS_COLOROP, TOP_DISABLE),
                (1, TSS_ALPHAOP, TOP_DISABLE),
            ] {
                self.tss(stage, state, value);
            }
            self.filter(TEXF_POINT);
            for kind in [D3DTS_WORLD, D3DTS_VIEW, D3DTS_PROJECTION] {
                self.transform(kind, &identity());
            }
        }
    }

    /// The back buffer, which the caller releases
    ///
    /// # Safety
    ///
    /// The device is alive.
    pub(crate) unsafe fn back_buffer(&self) -> *mut Object {
        let mut surface = ptr::null_mut();
        // SAFETY: A method of the device, Direct3D 9 has the swap chain in front and the mono
        // back buffer type after the index
        unsafe {
            if self.api.nine() {
                call!(
                    self.device,
                    self.api.get_back_buffer,
                    (u32, u32, u32, *mut *mut Object),
                    0,
                    0,
                    0,
                    &mut surface
                );
            } else {
                call!(
                    self.device,
                    self.api.get_back_buffer,
                    (u32, u32, *mut *mut Object),
                    0,
                    0,
                    &mut surface
                );
            }
        }
        surface
    }

    /// The back buffer's pixels as 0xRRGGBB, read through a lock
    ///
    /// # Safety
    ///
    /// The device is alive.
    unsafe fn pixels(&self) -> Result<Vec<u32>, String> {
        // SAFETY: Methods of the device and its back buffer, which is released again
        unsafe {
            let surface = self.back_buffer();
            if surface.is_null() {
                return Err("GetBackBuffer failed".into());
            }
            let mut locked = LockedRect {
                pitch: 0,
                bits: ptr::null_mut(),
            };
            let result = call!(
                surface,
                self.api.surface_lock_rect,
                (*mut LockedRect, *const c_void, u32),
                &mut locked,
                ptr::null(),
                D3DLOCK_READONLY
            );
            if result != 0 {
                Object::release(surface);
                return Err(format!("LockRect failed with {result:#x}"));
            }
            let mut out = Vec::with_capacity((SIZE * SIZE) as usize);
            for y in 0..SIZE as usize {
                let row = locked.bits.add(y * locked.pitch as usize);
                for x in 0..SIZE as usize {
                    out.push(if self.bpp == 16 {
                        let value = u32::from(row.add(x * 2).cast::<u16>().read_unaligned());
                        let expand =
                            |part: u32, bits: u32| (part << (8 - bits)) | (part >> (2 * bits - 8));
                        (expand(value >> 11, 5) << 16)
                            | (expand((value >> 5) & 63, 6) << 8)
                            | expand(value & 31, 5)
                    } else {
                        row.add(x * 4).cast::<u32>().read_unaligned() & 0xFF_FFFF
                    });
                }
            }
            call!(surface, self.api.surface_unlock_rect, ());
            Object::release(surface);
            Ok(out)
        }
    }

    /// Clears, draws a case and checks pixels against colors
    ///
    /// # Safety
    ///
    /// The device is alive.
    pub(crate) unsafe fn case(
        &self,
        report: &mut Report,
        name: &str,
        draw: impl FnOnce(&Self),
        expected: &[(u32, u32, u32)],
    ) {
        // SAFETY: Methods of the device
        let result = unsafe {
            self.reset();
            call!(
                self.device,
                self.api.clear,
                (u32, *const c_void, u32, u32, f32, u32),
                0,
                ptr::null(),
                // Only the 32 bpp depth buffer has stencil, clearing what isn't there fails
                D3DCLEAR_TARGET
                    | D3DCLEAR_ZBUFFER
                    | if self.bpp == 16 { 0 } else { D3DCLEAR_STENCIL },
                BACKGROUND,
                1.0,
                0
            );
            call!(self.device, self.api.begin_scene, ());
            draw(self);
            call!(self.device, self.api.end_scene, ());
            self.pixels()
        };
        let tolerance = if self.bpp == 16 { 10 } else { 4 };
        let result = result.and_then(|pixels| {
            for &(x, y, want) in expected {
                let got = pixels[(y * SIZE + x) as usize];
                let close = [16, 8, 0].iter().all(|shift| {
                    ((got >> shift) & 0xFF).abs_diff((want >> shift) & 0xFF) <= tolerance
                });
                if !close {
                    return Err(format!("pixel {x},{y} is {got:06x}, expected {want:06x}"));
                }
            }
            Ok(())
        });
        report.check(&format!("{} {name}", self.label()), result);
    }

    /// What the reports start with: the depth and the version
    fn label(&self) -> String {
        format!("{} bpp Direct3D {}", self.bpp, self.api.version)
    }
}

/// A 2x2 texture, red, green, blue and white, through the runtime's managed pool
///
/// # Safety
///
/// The device is alive.
unsafe fn create_texture(api: &Api, device: *mut Object) -> *mut Object {
    // SAFETY: Methods of the device and the new texture
    unsafe {
        let mut texture = ptr::null_mut();
        let (size, levels, usage) = (2, 1, 0);
        if api.nine() {
            // Without the shared handle Direct3D 9 takes last
            call!(
                device,
                api.create_texture,
                (u32, u32, u32, u32, u32, u32, *mut *mut Object, *mut c_void),
                size,
                size,
                levels,
                usage,
                D3DFMT_A8R8G8B8,
                D3DPOOL_MANAGED,
                &mut texture,
                ptr::null_mut()
            );
        } else {
            call!(
                device,
                api.create_texture,
                (u32, u32, u32, u32, u32, u32, *mut *mut Object),
                size,
                size,
                levels,
                usage,
                D3DFMT_A8R8G8B8,
                D3DPOOL_MANAGED,
                &mut texture
            );
        }
        if texture.is_null() {
            return texture;
        }
        let mut locked = LockedRect {
            pitch: 0,
            bits: ptr::null_mut(),
        };
        if call!(
            texture,
            api.texture_lock_rect,
            (u32, *mut LockedRect, *const c_void, u32),
            0,
            &mut locked,
            ptr::null(),
            0
        ) == 0
        {
            for (i, color) in [0xFFFF_0000_u32, 0xFF00_FF00, 0xFF00_00FF, 0xFFFF_FFFF]
                .into_iter()
                .enumerate()
            {
                let row = locked.bits.add((i / 2) * locked.pitch as usize);
                row.add((i % 2) * 4).cast::<u32>().write_unaligned(color);
            }
            call!(texture, api.texture_unlock_rect, (u32), 0);
        }
        texture
    }
}

/// # Safety
///
/// The window is ours.
unsafe fn open(
    api: &'static Api,
    hwnd: HWND,
    bpp: u32,
    width: u32,
    height: u32,
) -> Result<Test, String> {
    // SAFETY: COM calls on objects created here, released by close
    unsafe {
        let d3d = (api.create)(api.sdk_version);
        if d3d.is_null() {
            return Err(format!("Direct3DCreate{} failed", api.version));
        }
        let mut present = PresentParameters::<0>::new(hwnd, bpp, width, height);
        let mut present9 = PresentParameters::<1>::new(hwnd, bpp, width, height);
        let parameters: *mut c_void = if api.nine() {
            (&raw mut present9).cast()
        } else {
            (&raw mut present).cast()
        };
        let mut device = ptr::null_mut();
        let result = call!(
            d3d,
            api.create_device,
            (u32, u32, HWND, u32, *mut c_void, *mut *mut Object),
            D3DADAPTER_DEFAULT,
            D3DDEVTYPE_HAL,
            hwnd,
            D3DCREATE_HARDWARE_VERTEXPROCESSING | D3DCREATE_FPU_PRESERVE,
            parameters,
            &mut device
        );
        if result != 0 || device.is_null() {
            Object::release(d3d);
            return Err(format!("CreateDevice failed with {result:#x}"));
        }
        Ok(Test {
            api,
            d3d,
            device,
            texture: create_texture(api, device),
            bpp,
        })
    }
}

/// # Safety
///
/// The test's objects are alive.
unsafe fn close(test: &Test) {
    // SAFETY: Released once, children before their device
    unsafe {
        Object::release(test.texture);
        Object::release(test.device);
        Object::release(test.d3d);
    }
}

pub(crate) fn float(value: f32) -> u32 {
    value.to_bits()
}

/// Channels of a color mixed, `a` of `x` and the rest of `y`
pub(crate) fn mix(x: u32, y: u32, a: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |out, shift| {
        let (p, q) = (((x >> shift) & 0xFF) as f32, ((y >> shift) & 0xFF) as f32);
        out | (((p * a + q * (1.0 - a)).round() as u32) << shift)
    })
}

/// # Safety
///
/// The device is alive.
unsafe fn cases(report: &mut Report, test: &Test) {
    let s = SIZE as f32;
    // SAFETY: Each case uses the test's device
    unsafe {
        test.case(report, "clear", |_| {}, &[(10, 10, BACKGROUND)]);
        test.case(
            report,
            "pretransformed triangles",
            |t| t.draw(SCREEN_FVF, &quad(16.0, 16.0, 48.0, 48.0, 0.5, 0xFFFF_0000)),
            &[
                (32, 32, 0xFF_0000),
                (5, 5, BACKGROUND),
                (47, 47, 0xFF_0000),
                (48, 48, BACKGROUND),
            ],
        );
        test.case(
            report,
            "culling",
            |t| {
                t.rs(RS_CULLMODE, CULL_CCW);
                // Clockwise on the screen stays, counter-clockwise goes
                let v = |x, y, color| Screen {
                    x,
                    y,
                    z: 0.5,
                    rhw: 1.0,
                    color,
                    u: 0.0,
                    v: 0.0,
                };
                t.draw(
                    SCREEN_FVF,
                    &[
                        v(4.0, 4.0, 0xFFFF_0000),
                        v(30.0, 4.0, 0xFFFF_0000),
                        v(4.0, 30.0, 0xFFFF_0000),
                        v(60.0, 60.0, 0xFF00_FF00),
                        v(60.0, 34.0, 0xFF00_FF00),
                        v(34.0, 60.0, 0xFF00_FF00),
                    ],
                );
            },
            &[(10, 10, 0xFF_0000), (54, 54, BACKGROUND)],
        );
        test.case(
            report,
            "depth test",
            |t| {
                t.draw(SCREEN_FVF, &quad(8.0, 8.0, 56.0, 56.0, 0.5, 0xFF00_FF00));
                t.draw(SCREEN_FVF, &quad(8.0, 8.0, 56.0, 56.0, 0.7, 0xFF00_00FF));
                t.draw(SCREEN_FVF, &quad(8.0, 8.0, 32.0, 32.0, 0.3, 0xFFFF_0000));
            },
            &[(16, 16, 0xFF_0000), (40, 40, 0x00_FF00)],
        );
        test.case(
            report,
            "transforms",
            |t| {
                let mut world = identity();
                world[12] = 0.5;
                t.transform(D3DTS_WORLD, &world);
                t.draw(WORLD_FVF, &world_quad(-0.5, -0.5, 0.0, 0.5, 0xFFFF_FFFF));
            },
            &[
                (40, 32, 0xFF_FFFF),
                (24, 32, BACKGROUND),
                (40, 8, BACKGROUND),
            ],
        );
        if !test.api.nine() {
            let mut scale = identity();
            scale[0] = 0.5;
            let mut translation = identity();
            translation[12] = 0.5;
            test.case(
                report,
                "multiply transform",
                |t| {
                    t.transform(D3DTS_WORLD, &scale);
                    call!(
                        t.device,
                        DEVICE_MULTIPLY_TRANSFORM,
                        (u32, *const f32),
                        D3DTS_WORLD,
                        translation.as_ptr()
                    );
                    t.draw(WORLD_FVF, &world_quad(-0.5, -0.5, 0.0, 0.5, 0xFFFF_FFFF));
                },
                &[
                    (36, 32, 0xFF_FFFF),
                    (28, 32, BACKGROUND),
                    (44, 32, BACKGROUND),
                ],
            );

            // XP accepts MultiplyTransform during recording while recording only the SetTransform.
            test.transform(D3DTS_WORLD, &identity());
            report.capture(Some("d3d8-state-transform"));
            let begin = call!(test.device, DEVICE_BEGIN_STATE_BLOCK, ());
            let mut multiply = begin;
            let mut block = 0;
            let end = if begin == 0 {
                test.transform(D3DTS_WORLD, &scale);
                multiply = call!(
                    test.device,
                    DEVICE_MULTIPLY_TRANSFORM,
                    (u32, *const f32),
                    D3DTS_WORLD,
                    translation.as_ptr()
                );
                call!(test.device, DEVICE_END_STATE_BLOCK, (*mut u32), &mut block)
            } else {
                begin
            };
            let mut applied = end;
            test.case(
                report,
                "state block transform",
                |t| {
                    if end == 0 {
                        applied = call!(t.device, DEVICE_APPLY_STATE_BLOCK, (u32), block);
                    }
                    t.draw(WORLD_FVF, &world_quad(-0.5, -0.5, 0.0, 0.5, 0xFFFF_FFFF));
                },
                &[(28, 32, 0xFF_FFFF), (44, 32, BACKGROUND)],
            );
            report.capture(None);
            let mut deleted = end;
            if end == 0 {
                deleted = call!(test.device, DEVICE_DELETE_STATE_BLOCK, (u32), block);
            }
            report.check(
                &format!("{} state block operations", test.label()),
                (begin | multiply | end | applied | deleted == 0).then_some(()).ok_or_else(|| {
                    format!("Begin {begin:08x}, Multiply {multiply:08x}, End {end:08x}, Apply {applied:08x}, Delete {deleted:08x}")
                }),
            );
        }
        test.case(
            report,
            "texture",
            |t| {
                t.set_texture(t.texture);
                t.tss(0, TSS_COLORARG1, TA_TEXTURE);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, s, s, 0.5, 0xFFFF_FFFF));
            },
            &[
                (16, 16, 0xFF_0000),
                (48, 16, 0x00_FF00),
                (16, 48, 0x00_00FF),
                (48, 48, 0xFF_FFFF),
            ],
        );
        test.case(
            report,
            "texture stages",
            |t| {
                t.set_texture(t.texture);
                t.tss(0, TSS_COLOROP, TOP_MODULATE);
                t.tss(0, TSS_COLORARG1, TA_TEXTURE);
                t.tss(0, TSS_COLORARG2, TA_DIFFUSE);
                t.tss(1, TSS_COLOROP, TOP_ADD);
                t.tss(1, TSS_COLORARG1, TA_CURRENT);
                t.tss(1, TSS_COLORARG2, TA_TFACTOR);
                t.tss(1, TSS_ALPHAOP, TOP_SELECTARG1);
                t.tss(1, TSS_ALPHAARG1, TA_CURRENT);
                t.tss(1, TSS_ALPHAARG2, TA_CURRENT);
                t.rs(RS_TEXTUREFACTOR, 0x0020_0000);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, s, s, 0.5, 0xFF80_8080));
            },
            &[(16, 16, 0xA0_0000), (48, 48, 0xA0_8080)],
        );
        test.case(
            report,
            "alpha blending",
            |t| {
                t.rs(RS_ALPHABLENDENABLE, 1);
                t.rs(RS_SRCBLEND, BLEND_SRCALPHA);
                t.rs(RS_DESTBLEND, BLEND_INVSRCALPHA);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, s, s, 0.5, 0x80FF_0000));
            },
            &[(32, 32, mix(0xFF_0000, BACKGROUND, 128.0 / 255.0))],
        );
        test.case(
            report,
            "alpha test",
            |t| {
                t.rs(RS_ALPHATESTENABLE, 1);
                t.rs(RS_ALPHAREF, 0x80);
                t.rs(RS_ALPHAFUNC, CMP_GREATER);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, 32.0, s, 0.5, 0x40FF_0000));
                t.draw(SCREEN_FVF, &quad(32.0, 0.0, s, s, 0.5, 0xC0FF_0000));
            },
            &[(16, 32, BACKGROUND), (48, 32, 0xFF_0000)],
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
                    t.api.set_material,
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
                call!(t.device, t.api.set_light, (u32, *const Light), 0, &light);
                call!(t.device, t.api.light_enable, (u32, BOOL), 0, 1);
                t.draw(WORLD_FVF, &world_quad(-1.0, -1.0, 1.0, 1.0, 0xFF00_0000));
            },
            &[(32, 32, 0xFF_8040)],
        );
        test.case(
            report,
            "table fog",
            |t| {
                t.rs(RS_FOGENABLE, 1);
                t.rs(RS_FOGTABLEMODE, FOG_LINEAR);
                t.rs(RS_FOGSTART, float(0.0));
                t.rs(RS_FOGEND, float(1.0));
                t.rs(RS_FOGCOLOR, 0x0000_00FF);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, s, s, 0.5, 0xFFFF_FFFF));
            },
            &[(32, 32, mix(0xFF_FFFF, 0x00_00FF, 0.5))],
        );
    }
    if test.bpp == 16 {
        return;
    }
    // SAFETY: The case uses the test's device
    unsafe {
        // For the replay tests
        if test.bpp == 32 {
            report.capture(Some("d3d8-stencil"));
        }
        test.case(
            report,
            "stencil",
            |t| {
                t.rs(RS_STENCILENABLE, 1);
                t.rs(RS_STENCILFUNC, CMP_ALWAYS);
                t.rs(RS_STENCILPASS, STENCILOP_REPLACE);
                t.rs(RS_STENCILREF, 1);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, 32.0, s, 0.5, 0xFFFF_0000));
                t.rs(RS_STENCILFUNC, CMP_EQUAL);
                t.rs(RS_STENCILPASS, STENCILOP_KEEP);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, s, s, 0.5, 0xFF00_FF00));
            },
            &[(16, 32, 0x00_FF00), (48, 32, BACKGROUND)],
        );
        if test.bpp == 32 {
            report.capture(None);
        }
    }
}

/// A buffer of the device filled with `data`, a vertex buffer of `fvf` or an index buffer of
/// `format`
///
/// # Safety
///
/// The device is alive.
unsafe fn buffer<T: Copy>(
    device: *mut Object,
    vertices: Option<u32>,
    format: u32,
    data: &[T],
) -> *mut Object {
    // SAFETY: Methods of the device and the new buffer
    unsafe {
        let size = size_of_val(data) as u32;
        let mut buffer = ptr::null_mut();
        if let Some(fvf) = vertices {
            call!(
                device,
                DEVICE_CREATE_VERTEX_BUFFER,
                (u32, u32, u32, u32, *mut *mut Object),
                size,
                D3DUSAGE_WRITEONLY,
                fvf,
                D3DPOOL_DEFAULT,
                &mut buffer
            );
        } else {
            call!(
                device,
                DEVICE_CREATE_INDEX_BUFFER,
                (u32, u32, u32, u32, *mut *mut Object),
                size,
                D3DUSAGE_WRITEONLY,
                format,
                D3DPOOL_DEFAULT,
                &mut buffer
            );
        }
        if buffer.is_null() {
            return buffer;
        }
        let mut bits: *mut u8 = ptr::null_mut();
        if call!(
            buffer,
            BUFFER_LOCK,
            (u32, u32, *mut *mut u8, u32),
            0,
            size,
            &mut bits,
            0
        ) == 0
        {
            ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), bits, size as usize);
            call!(buffer, BUFFER_UNLOCK, ());
        }
        buffer
    }
}

/// A cube map of 4x4 faces, +X red, -X green, +Y blue, -Y white, +Z yellow, -Z magenta
///
/// # Safety
///
/// The device is alive.
unsafe fn cube_texture(device: *mut Object) -> *mut Object {
    // SAFETY: Methods of the device and the new cube map
    unsafe {
        let mut cube = ptr::null_mut();
        call!(
            device,
            DEVICE_CREATE_CUBE_TEXTURE,
            (u32, u32, u32, u32, u32, *mut *mut Object),
            4,
            1,
            0,
            D3DFMT_A8R8G8B8,
            D3DPOOL_MANAGED,
            &mut cube
        );
        if cube.is_null() {
            return cube;
        }
        for (face, color) in [
            0xFFFF_0000_u32,
            0xFF00_FF00,
            0xFF00_00FF,
            0xFFFF_FFFF,
            0xFFFF_FF00,
            0xFFFF_00FF,
        ]
        .into_iter()
        .enumerate()
        {
            let mut locked = LockedRect {
                pitch: 0,
                bits: ptr::null_mut(),
            };
            if call!(
                cube,
                CUBE_LOCK_RECT,
                (u32, u32, *mut LockedRect, *const c_void, u32),
                face as u32,
                0,
                &mut locked,
                ptr::null(),
                0
            ) == 0
            {
                for y in 0..4 {
                    for x in 0..4 {
                        locked
                            .bits
                            .add(y * locked.pitch as usize + x * 4)
                            .cast::<u32>()
                            .write_unaligned(color);
                    }
                }
                call!(cube, CUBE_UNLOCK_RECT, (u32, u32), face as u32, 0);
            }
        }
        cube
    }
}

/// The fixed function features of DirectX 8 and 8.1: buffers, points, blend operations, write
/// masks, vertex blending, declarations with several streams, tweening, cube maps and the stage
/// registers
///
/// # Safety
///
/// The device is alive.
unsafe fn dx8_cases(report: &mut Report, test: &Test) {
    let s = SIZE as f32;
    // SAFETY: Each case uses the test's device and releases what it creates
    unsafe {
        let device = test.device;
        let quad_vertices = quad(16.0, 16.0, 48.0, 48.0, 0.5, 0xFF00_FF00);
        let vertices = buffer(device, Some(SCREEN_FVF), 0, &quad_vertices);
        test.case(
            report,
            "vertex buffer",
            |t| {
                call!(t.device, DEVICE_SET_VERTEX_SHADER, (u32), SCREEN_FVF);
                call!(
                    t.device,
                    DEVICE_SET_STREAM_SOURCE,
                    (u32, *mut Object, u32),
                    0,
                    vertices,
                    size_of::<Screen>() as u32
                );
                call!(
                    t.device,
                    DEVICE_DRAW_PRIMITIVE,
                    (u32, u32, u32),
                    D3DPT_TRIANGLELIST,
                    0,
                    2
                );
            },
            &[(32, 32, 0x00_FF00), (8, 8, BACKGROUND)],
        );
        // 32 bit indices past a base vertex: a red quad after 100 unused vertices
        let mut many = vec![quad_vertices[0]; 104];
        for (i, corner) in [(0.0, 0.0), (s, 0.0), (s, s), (0.0, s)]
            .into_iter()
            .enumerate()
        {
            many[100 + i] = Screen {
                x: corner.0 / 2.0,
                y: corner.1 / 2.0,
                color: 0xFFFF_0000,
                ..quad_vertices[0]
            };
        }
        let indexed = buffer(device, Some(SCREEN_FVF), 0, &many);
        let indices = buffer(device, None, D3DFMT_INDEX32, &[0_u32, 1, 3, 1, 2, 3]);
        test.case(
            report,
            "32 bit indices with a base vertex",
            |t| {
                call!(t.device, DEVICE_SET_VERTEX_SHADER, (u32), SCREEN_FVF);
                call!(
                    t.device,
                    DEVICE_SET_STREAM_SOURCE,
                    (u32, *mut Object, u32),
                    0,
                    indexed,
                    size_of::<Screen>() as u32
                );
                call!(
                    t.device,
                    DEVICE_SET_INDICES,
                    (*mut Object, u32),
                    indices,
                    100
                );
                call!(
                    t.device,
                    DEVICE_DRAW_INDEXED_PRIMITIVE,
                    (u32, u32, u32, u32, u32),
                    D3DPT_TRIANGLELIST,
                    0,
                    4,
                    0,
                    2
                );
            },
            &[(16, 16, 0xFF_0000), (48, 48, BACKGROUND)],
        );
        test.case(
            report,
            "point sprites",
            |t| {
                t.set_texture(t.texture);
                t.tss(0, TSS_COLORARG1, TA_TEXTURE);
                t.rs(RS_POINTSPRITEENABLE, 1);
                t.rs(RS_POINTSIZE, float(32.0));
                let point = [Screen {
                    x: 32.0,
                    y: 32.0,
                    ..quad_vertices[0]
                }];
                call!(t.device, DEVICE_SET_VERTEX_SHADER, (u32), SCREEN_FVF);
                call!(
                    t.device,
                    t.api.draw_primitive_up,
                    (u32, u32, *const c_void, u32),
                    D3DPT_POINTLIST,
                    1,
                    point.as_ptr().cast(),
                    size_of::<Screen>() as u32
                );
                t.rs(RS_POINTSPRITEENABLE, 0);
                t.rs(RS_POINTSIZE, float(1.0));
            },
            &[
                (24, 24, 0xFF_0000),
                (40, 24, 0x00_FF00),
                (24, 40, 0x00_00FF),
                (40, 40, 0xFF_FFFF),
                (8, 8, BACKGROUND),
            ],
        );
        test.case(
            report,
            "blend operation",
            |t| {
                t.rs(RS_ALPHABLENDENABLE, 1);
                t.rs(RS_SRCBLEND, BLEND_ONE);
                t.rs(RS_DESTBLEND, BLEND_ONE);
                t.rs(RS_BLENDOP, BLENDOP_MAX);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, s, s, 0.5, 0xFF40_4040));
                t.rs(RS_BLENDOP, 1);
            },
            &[(32, 32, 0x40_4060)],
        );
        test.case(
            report,
            "color write mask",
            |t| {
                t.rs(RS_COLORWRITEENABLE, 0x1);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, s, s, 0.5, 0xFFFF_FFFF));
                t.rs(RS_COLORWRITEENABLE, 0xF);
            },
            &[(32, 32, 0xFF_4060)],
        );
        test.case(
            report,
            "vertex blending",
            |t| {
                // Half of the identity and half of a translation by 1: halfway right
                let mut moved = identity();
                moved[12] = 1.0;
                t.transform(D3DTS_WORLD1, &moved);
                t.rs(RS_VERTEXBLEND, VBF_1WEIGHTS);
                #[repr(C)]
                #[derive(Clone, Copy)]
                struct Blended {
                    position: [f32; 3],
                    weight: f32,
                    color: u32,
                }
                let v = |x: f32, y: f32| Blended {
                    position: [x, y, 0.5],
                    weight: 0.5,
                    color: 0xFFFF_FFFF,
                };
                let (x0, x1, y0, y1) = (-1.0, -0.5, -0.5, 0.5);
                t.draw(
                    D3DFVF_XYZB1 | D3DFVF_DIFFUSE,
                    &[
                        v(x0, y1),
                        v(x1, y1),
                        v(x0, y0),
                        v(x1, y1),
                        v(x1, y0),
                        v(x0, y0),
                    ],
                );
                t.rs(RS_VERTEXBLEND, 0);
                t.transform(D3DTS_WORLD1, &identity());
            },
            &[(24, 32, 0xFF_FFFF), (8, 32, BACKGROUND)],
        );
        // Positions from stream 0, colors from stream 1
        let positions: Vec<[f32; 3]> = [
            (-0.5, 0.5),
            (0.5, 0.5),
            (-0.5, -0.5),
            (0.5, 0.5),
            (0.5, -0.5),
            (-0.5, -0.5),
        ]
        .iter()
        .map(|&(x, y)| [x, y, 0.5])
        .collect();
        let shifted: Vec<[f32; 3]> = positions.iter().map(|p| [p[0] + 1.0, p[1], p[2]]).collect();
        let position_buffer = buffer(device, Some(0), 0, &positions);
        let shifted_buffer = buffer(device, Some(0), 0, &shifted);
        let color_buffer = buffer(device, Some(0), 0, &[0xFF00_00FF_u32; 6]);
        let declare = |tokens: &[u32]| {
            let mut handle = 0;
            call!(
                device,
                DEVICE_CREATE_VERTEX_SHADER,
                (*const u32, *const u32, *mut u32, u32),
                tokens.as_ptr(),
                ptr::null(),
                &mut handle,
                0
            );
            handle
        };
        let streams = declare(&[
            vsd_stream(0),
            vsd_reg(VSDE_POSITION, VSDT_FLOAT3),
            vsd_stream(1),
            vsd_reg(VSDE_DIFFUSE, VSDT_D3DCOLOR),
            VSD_END,
        ]);
        test.case(
            report,
            "two streams through a declaration",
            |t| {
                call!(t.device, DEVICE_SET_VERTEX_SHADER, (u32), streams);
                call!(
                    t.device,
                    DEVICE_SET_STREAM_SOURCE,
                    (u32, *mut Object, u32),
                    0,
                    position_buffer,
                    12
                );
                call!(
                    t.device,
                    DEVICE_SET_STREAM_SOURCE,
                    (u32, *mut Object, u32),
                    1,
                    color_buffer,
                    4
                );
                call!(
                    t.device,
                    DEVICE_DRAW_PRIMITIVE,
                    (u32, u32, u32),
                    D3DPT_TRIANGLELIST,
                    0,
                    2
                );
            },
            &[(32, 32, 0x00_00FF), (4, 4, BACKGROUND)],
        );
        let tween = declare(&[
            vsd_stream(0),
            vsd_reg(VSDE_POSITION, VSDT_FLOAT3),
            vsd_stream(1),
            vsd_reg(VSDE_DIFFUSE, VSDT_D3DCOLOR),
            vsd_stream(2),
            vsd_reg(VSDE_POSITION2, VSDT_FLOAT3),
            VSD_END,
        ]);
        test.case(
            report,
            "tweening",
            |t| {
                t.rs(RS_VERTEXBLEND, VBF_TWEENING);
                t.rs(RS_TWEENFACTOR, float(0.5));
                call!(t.device, DEVICE_SET_VERTEX_SHADER, (u32), tween);
                call!(
                    t.device,
                    DEVICE_SET_STREAM_SOURCE,
                    (u32, *mut Object, u32),
                    0,
                    position_buffer,
                    12
                );
                call!(
                    t.device,
                    DEVICE_SET_STREAM_SOURCE,
                    (u32, *mut Object, u32),
                    1,
                    color_buffer,
                    4
                );
                call!(
                    t.device,
                    DEVICE_SET_STREAM_SOURCE,
                    (u32, *mut Object, u32),
                    2,
                    shifted_buffer,
                    12
                );
                call!(
                    t.device,
                    DEVICE_DRAW_PRIMITIVE,
                    (u32, u32, u32),
                    D3DPT_TRIANGLELIST,
                    0,
                    2
                );
                t.rs(RS_VERTEXBLEND, 0);
            },
            &[(40, 32, 0x00_00FF), (20, 32, BACKGROUND)],
        );
        let cube = cube_texture(device);
        test.case(
            report,
            "cube maps on texture stages 0 and 7",
            |t| {
                t.set_texture(cube);
                t.tss(0, TSS_COLORARG1, TA_TEXTURE);
                // Pretransformed vertices with a 3D coordinate: +X on the left, -Y on the right
                #[repr(C)]
                #[derive(Clone, Copy)]
                struct Direction {
                    x: f32,
                    y: f32,
                    z: f32,
                    rhw: f32,
                    tex: [f32; 3],
                }
                let half = |x0: f32, x1: f32, tex: [f32; 3]| {
                    let v = |x, y| Direction {
                        x,
                        y,
                        z: 0.5,
                        rhw: 1.0,
                        tex,
                    };
                    [
                        v(x0, 0.0),
                        v(x1, 0.0),
                        v(x0, s),
                        v(x1, 0.0),
                        v(x1, s),
                        v(x0, s),
                    ]
                };
                let fvf = D3DFVF_XYZRHW | D3DFVF_TEX1 | D3DFVF_TEXCOORDSIZE3_0;
                t.draw(fvf, &half(0.0, 32.0, [1.0, 0.0, 0.0]));
                t.set_texture(ptr::null_mut());
                for stage in 0..7 {
                    t.tss(stage, TSS_COLOROP, TOP_SELECTARG1);
                    t.tss(stage, TSS_COLORARG1, TA_CURRENT);
                }
                t.set_texture_at(7, cube);
                t.tss(7, TSS_COLOROP, TOP_SELECTARG1);
                t.tss(7, TSS_COLORARG1, TA_TEXTURE);
                t.tss(7, TSS_TEXCOORDINDEX, 0);
                t.draw(fvf, &half(32.0, s, [0.0, -1.0, 0.0]));
                t.set_texture_at(7, ptr::null_mut());
                for stage in 1..8 {
                    t.tss(stage, TSS_COLOROP, TOP_DISABLE);
                }
            },
            &[(16, 32, 0xFF_0000), (48, 32, 0xFF_FFFF)],
        );
        test.case(
            report,
            "multiply add and the temporary register",
            |t| {
                // Stage 0 keeps the factor in TEMP, stage 1 multiplies the diffuse color and adds it
                t.rs(RS_TEXTUREFACTOR, 0x0020_2020);
                t.tss(0, TSS_COLORARG1, TA_TFACTOR);
                t.tss(0, TSS_RESULTARG, TA_TEMP);
                t.tss(1, TSS_COLOROP, TOP_MULTIPLYADD);
                t.tss(1, TSS_COLORARG0, TA_TEMP);
                t.tss(1, TSS_COLORARG1, TA_DIFFUSE);
                t.tss(1, TSS_COLORARG2, TA_DIFFUSE);
                t.tss(1, TSS_ALPHAOP, TOP_SELECTARG1);
                t.tss(1, TSS_ALPHAARG1, TA_DIFFUSE);
                t.draw(SCREEN_FVF, &quad(0.0, 0.0, s, s, 0.5, 0xFF80_8080));
                t.tss(0, TSS_RESULTARG, TA_CURRENT);
                t.tss(1, TSS_COLORARG0, TA_CURRENT);
            },
            &[(32, 32, 0x60_6060)],
        );
        call!(device, DEVICE_DELETE_VERTEX_SHADER, (u32), streams);
        call!(device, DEVICE_DELETE_VERTEX_SHADER, (u32), tween);
        for object in [
            vertices,
            indexed,
            indices,
            position_buffer,
            shifted_buffer,
            color_buffer,
            cube,
        ] {
            Object::release(object);
        }
    }
}

/// Writes through a lock between draws: the GPU renders over what the CPU wrote
///
/// # Safety
///
/// The device is alive.
unsafe fn cpu_writes(report: &mut Report, test: &Test) {
    let s = SIZE as f32;
    // SAFETY: Methods of the device and its back buffer, which is released again
    unsafe {
        test.case(
            report,
            "writes through a lock",
            |t| {
                let surface = t.back_buffer();
                if surface.is_null() {
                    return;
                }
                let mut locked = LockedRect {
                    pitch: 0,
                    bits: ptr::null_mut(),
                };
                if call!(
                    surface,
                    t.api.surface_lock_rect,
                    (*mut LockedRect, *const c_void, u32),
                    &mut locked,
                    ptr::null(),
                    0
                ) == 0
                {
                    for y in 0..8 {
                        let row = locked.bits.add(y * locked.pitch as usize);
                        for x in 0..SIZE as usize {
                            if t.bpp == 16 {
                                row.add(x * 2).cast::<u16>().write_unaligned(0xF81F);
                            } else {
                                row.add(x * 4).cast::<u32>().write_unaligned(0xFF_00FF);
                            }
                        }
                    }
                    call!(surface, t.api.surface_unlock_rect, ());
                }
                Object::release(surface);
                t.draw(SCREEN_FVF, &quad(32.0, 32.0, s, s, 0.5, 0xFFFF_0000));
            },
            &[(4, 4, 0xFF_00FF), (40, 40, 0xFF_0000), (16, 40, BACKGROUND)],
        );
    }
}

/// Presents a picture into the window at the screen's top left, the page checks it
///
/// # Safety
///
/// The device is alive.
unsafe fn present(report: &mut Report, test: &Test) {
    // SAFETY: Methods of the device
    unsafe {
        test.reset();
        call!(
            test.device,
            test.api.clear,
            (u32, *const c_void, u32, u32, f32, u32),
            0,
            ptr::null(),
            D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER,
            0x00_FF00,
            1.0,
            0
        );
        call!(test.device, test.api.begin_scene, ());
        test.draw(
            SCREEN_FVF,
            &quad(32.0, 0.0, SIZE as f32, SIZE as f32, 0.5, 0xFFFF_0000),
        );
        call!(test.device, test.api.end_scene, ());
        call!(
            test.device,
            test.api.present,
            (*const c_void, *const c_void, HWND, *const c_void),
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null()
        );
    }
    settle();
    let label = test.label();
    report.line(&format!("CHECK-SCREEN 16 32 00ff00 {label} present left"));
    report.line(&format!("CHECK-SCREEN 48 32 ff0000 {label} present right"));
}

/// Runs the cases of Direct3D 8 or 9, `extra` has the cases of the version alone
pub(crate) fn run_with(
    report: &mut Report,
    bpp: u32,
    api: &'static Api,
    extra: unsafe fn(&mut Report, &Test),
) {
    let hwnd = create_window(SIZE as i32, SIZE as i32);
    settle();
    // SAFETY: The window is ours, the test's objects live until close
    match unsafe { open(api, hwnd, bpp, SIZE, SIZE) } {
        // SAFETY: The device lives until close
        Ok(test) => unsafe {
            if test.texture.is_null() {
                report.check(
                    &format!("{} texture", test.label()),
                    Err("CreateTexture failed".into()),
                );
            }
            cases(report, &test);
            cpu_writes(report, &test);
            extra(report, &test);
            present(report, &test);
            close(&test);
        },
        Err(error) => report.check(
            &format!("{bpp} bpp Direct3D {} device", api.version),
            Err(error),
        ),
    }
    // SAFETY: The test's own window
    unsafe { destroy_window(hwnd) };
    settle();
}

pub fn run(report: &mut Report, bpp: u32) {
    run_with(report, bpp, &EIGHT, dx8_cases);
}

/// Presents a back buffer as wide as the screen, like a maximized window, in a mode whose pitch
/// isn't a multiple of 8 at 16 bpp, where DirectDraw's own allocation doesn't fit a row in the heap
pub fn maximized(report: &mut Report, bpp: u32) {
    let (width, height) = (1366, 768);
    if !set_mode(width, height, bpp) {
        report.check(
            &format!("{bpp} bpp {width}x{height} desktop"),
            Err("mode change failed".into()),
        );
        return;
    }
    let hwnd = create_window(width as i32, height as i32);
    settle();
    // SAFETY: The window is ours, the test's objects live until close
    match unsafe { open(&EIGHT, hwnd, bpp, width, height) } {
        // SAFETY: The device lives until close
        Ok(test) => unsafe {
            call!(
                test.device,
                test.api.clear,
                (u32, *const c_void, u32, u32, f32, u32),
                0,
                ptr::null(),
                D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER,
                0x00_FF00,
                1.0,
                0
            );
            let result = call!(
                test.device,
                test.api.present,
                (*const c_void, *const c_void, HWND, *const c_void),
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null()
            );
            report.check(
                &format!("{} maximized present", test.label()),
                if result == 0 {
                    Ok(())
                } else {
                    Err(format!("Present failed with {result:#x}"))
                },
            );
            settle();
            report.line(&format!(
                "CHECK-SCREEN {} {} 00ff00 {} maximized",
                width - 1,
                height - 1,
                test.label()
            ));
            close(&test);
        },
        Err(error) => report.check(
            &format!("{bpp} bpp Direct3D 8 maximized device"),
            Err(error),
        ),
    }
    // SAFETY: The test's own window
    unsafe { destroy_window(hwnd) };
    settle();
}
