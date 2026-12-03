/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Direct3D 6 cases: IDirect3D3 and IDirect3DDevice3 of DirectDraw 4 on the HAL device, which
//! the runtime drives with DirectX 7's DrawPrimitives2. 8-bit palettized textures through texture
//! handles and through SetTexture, palette changes, lights and materials of the DirectX 6 API, depth
//! fills, and a Direct3D Retained Mode scene, read back through DirectDraw locks.

use std::ffi::c_void;
use std::ptr;

use v86::win32::*;

use crate::d3d::*;
use crate::d3d7::{compare, locked, surface};
use crate::ddraw::{IID_IDIRECTDRAW4, Object, PixelFormat, SurfaceDesc2};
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
const DDPF_PALETTEINDEXED8: u32 = 0x20;
const DDPF_RGB: u32 = 0x40;
const DDPF_ZBUFFER: u32 = 0x400;
const DDPCAPS_8BIT: u32 = 0x4;
const DDPCAPS_ALLOW256: u32 = 0x40;
const DDBLT_DEPTHFILL: u32 = 0x2_0000;
const DDBLT_WAIT: u32 = 0x100_0000;
const DDBD_8: u32 = 0x800;
const D3DFVF_SPECULAR: u32 = 0x80;
const D3DFVF_TLVERTEX: u32 = D3DFVF_XYZRHW | D3DFVF_DIFFUSE | D3DFVF_SPECULAR | D3DFVF_TEX1;
const D3DFVF_VERTEX: u32 = D3DFVF_XYZ | D3DFVF_NORMAL | D3DFVF_TEX1;
const D3DVT_TLVERTEX: u32 = 3;
const D3DTRANSFORMSTATE_WORLD: u32 = 1;
const D3DTRANSFORMSTATE_VIEW: u32 = 2;
const D3DTRANSFORMSTATE_PROJECTION: u32 = 3;
const RS_TEXTUREHANDLE: u32 = 1;
const RS_WRAPU: u32 = 5;
const RS_ZWRITEENABLE: u32 = 14;
const RS_TEXTUREMAPBLEND: u32 = 21;
const RS_COLORKEYENABLE: u32 = 41;
const D3DTBLEND_DECAL: u32 = 1;
const D3DTBLEND_MODULATE: u32 = 2;
const TSS_COLORARG2: u32 = 3;
const TOP_MODULATE: u32 = 4;
const D3DLIGHTSTATE_MATERIAL: u32 = 1;
const D3DLIGHTSTATE_AMBIENT: u32 = 2;
const D3DLIGHT_SPOT: u32 = 2;
const D3DLIGHT_ACTIVE: u32 = 1;
/// The ambient light of LEGO Rock Raiders, 10 of 255
const AMBIENT: u32 = 0x0A_0A0A;
const AMBIENT_LEVEL: f32 = 10.0 / 255.0;
/// Lit colors differ by the runtime's rounding
const LIT_TOLERANCE: u32 = 16;
const D3DRMLIGHT_AMBIENT: u32 = 0;
const D3DRMLIGHT_SPOT: u32 = 2;
const D3DRMLIGHT_DIRECTIONAL: u32 = 3;
const D3DRMCLEAR_ALL: u32 = 0x7;
const D3DRMFPTF_PALETTIZED: u32 = 0x4;

pub(crate) const IID_IDIRECTDRAWSURFACE: GUID = GUID(
    0x6c14_db81,
    0xa733,
    0x11ce,
    [0xa5, 0x21, 0x00, 0x20, 0xaf, 0x0b, 0xe5, 0x60],
);
const IID_IDIRECT3D3: GUID = GUID(
    0xbb22_3240,
    0xe72b,
    0x11d0,
    [0xa9, 0xb4, 0x00, 0xaa, 0x00, 0xc0, 0x99, 0x3e],
);
pub(crate) const IID_IDIRECT3D_HAL_DEVICE: GUID = GUID(
    0x84e6_3de0,
    0x46aa,
    0x11cf,
    [0x81, 0x6f, 0x00, 0x00, 0xc0, 0x20, 0x15, 0x6e],
);
const IID_IDIRECT3D_RGB_DEVICE: GUID = GUID(
    0xa466_5c60,
    0x2673,
    0x11cf,
    [0xa3, 0x1a, 0x00, 0xaa, 0x00, 0xb9, 0x33, 0x56],
);
const IID_IDIRECT3D_DEVICE2: GUID = GUID(
    0x9328_1501,
    0x8cf8,
    0x11d0,
    [0x89, 0xab, 0x00, 0xa0, 0xc9, 0x05, 0x41, 0x29],
);
const IID_IDIRECT3D_TEXTURE2: GUID = GUID(
    0x9328_1502,
    0x8cf8,
    0x11d0,
    [0x89, 0xab, 0x00, 0xa0, 0xc9, 0x05, 0x41, 0x29],
);
const IID_IDIRECT3DRM2: GUID = GUID(
    0x4516_ecc8,
    0x8f20,
    0x11d0,
    [0x9b, 0x6d, 0x00, 0x00, 0xc0, 0x78, 0x1b, 0xc3],
);
const IID_IDIRECT3DRM3: GUID = GUID(
    0x4516_ec83,
    0x8f20,
    0x11d0,
    [0x9b, 0x6d, 0x00, 0x00, 0xc0, 0x78, 0x1b, 0xc3],
);

// The methods of IDirectDraw4, IDirectDrawSurface4, IDirectDrawPalette, IDirect3D3,
// IDirect3DDevice3, IDirect3DDevice2, IDirect3DViewport3, IDirect3DMaterial3, IDirect3DLight and
// IDirect3DTexture2
const QUERY_INTERFACE: usize = 0;
const DD_CREATE_PALETTE: usize = 5;
const DD_SET_COOPERATIVE_LEVEL: usize = 20;
const SURFACE_ADD_ATTACHED_SURFACE: usize = 3;
const SURFACE_BLT: usize = 5;
const SURFACE_SET_PALETTE: usize = 31;
const PALETTE_SET_ENTRIES: usize = 6;
const D3D_CREATE_LIGHT: usize = 4;
const D3D_CREATE_MATERIAL: usize = 5;
const D3D_CREATE_VIEWPORT: usize = 6;
const D3D_CREATE_DEVICE: usize = 8;
const DEVICE_GET_CAPS: usize = 3;
const DEVICE_ADD_VIEWPORT: usize = 5;
const DEVICE_BEGIN_SCENE: usize = 9;
const DEVICE_END_SCENE: usize = 10;
const DEVICE_SET_CURRENT_VIEWPORT: usize = 12;
const DEVICE_SET_RENDER_STATE: usize = 22;
const DEVICE_SET_LIGHT_STATE: usize = 24;
const DEVICE_SET_TRANSFORM: usize = 25;
const DEVICE_DRAW_PRIMITIVE: usize = 28;
const DEVICE_DRAW_INDEXED_PRIMITIVE: usize = 29;
const DEVICE_SET_TEXTURE: usize = 38;
const DEVICE_SET_TEXTURE_STAGE_STATE: usize = 40;
const DEVICE2_BEGIN_SCENE: usize = 10;
const DEVICE2_END_SCENE: usize = 11;
const DEVICE2_SET_RENDER_STATE: usize = 23;
const DEVICE2_DRAW_PRIMITIVE: usize = 29;
const VIEWPORT_ADD_LIGHT: usize = 13;
const VIEWPORT_DELETE_LIGHT: usize = 14;
const VIEWPORT_SET_VIEWPORT2: usize = 17;
const VIEWPORT_CLEAR2: usize = 20;
const MATERIAL_SET_MATERIAL: usize = 3;
const MATERIAL_GET_HANDLE: usize = 5;
const LIGHT_SET_LIGHT: usize = 4;
const TEXTURE_GET_HANDLE: usize = 3;

// The methods of IDirect3DRM3, IDirect3DRMDevice3, IDirect3DRMFrame3, IDirect3DRMMeshBuilder3,
// IDirect3DRMViewport2 and IDirect3DRMLight
const RM_CREATE_FRAME: usize = 4;
const RM_CREATE_MESH_BUILDER: usize = 6;
const RM_CREATE_TEXTURE: usize = 10;
const RM_CREATE_LIGHT_RGB: usize = 12;
const RM_CREATE_DEVICE_FROM_SURFACE: usize = 15;
const RM_CREATE_VIEWPORT: usize = 20;
const RM_DEVICE_UPDATE: usize = 14;
const RM_DEVICE_GET_COLOR_MODEL: usize = 31;
const RM_DEVICE_GET_DIRECT3D_DEVICE2: usize = 38;
const RM_DEVICE_FIND_PREFERRED_TEXTURE_FORMAT: usize = 39;
const FRAME_ADD_LIGHT: usize = 12;
const FRAME_ADD_VISUAL: usize = 18;
const FRAME3_SET_SCENE_BACKGROUND_RGB: usize = 48;
const FRAME_SET_SCENE_BACKGROUND_RGB: usize = 49;
const FRAME3_SET_POSITION: usize = 60;
const FRAME_SET_POSITION: usize = 61;
const BUILDER_ADD_FACES: usize = 23;
const BUILDER_SET_TEXTURE: usize = 27;
const BUILDER_SET_TEXTURE_COORDINATES: usize = 34;
const RM_VIEWPORT_CLEAR: usize = 12;
const RM_VIEWPORT_RENDER: usize = 13;
const RM_LIGHT_SET_TYPE: usize = 11;
const RM_LIGHT_SET_UMBRA: usize = 15;
const RM_LIGHT_SET_PENUMBRA: usize = 16;

#[link(name = "ddraw")]
unsafe extern "system" {
    fn DirectDrawCreate(guid: *const GUID, dd: *mut *mut Object, outer: *mut c_void) -> i32;
}

#[link(name = "d3drm")]
unsafe extern "system" {
    fn Direct3DRMCreate(rm: *mut *mut Object) -> i32;
}

/// The texels of the palettized textures: index 1 to 4 from the top left
const PALETTE: [u32; 4] = [0xFF_0000, 0x00_FF00, 0x00_00FF, 0xFF_FF00];
/// What SetEntries changes them to
const CHANGED: [u32; 4] = [0xFF_00FF, 0x00_FFFF, 0xFF_FFFF, 0xFF_8000];

/// D3DTLVERTEX
#[repr(C)]
#[derive(Clone, Copy)]
struct TlVertex {
    x: f32,
    y: f32,
    z: f32,
    rhw: f32,
    color: u32,
    specular: u32,
    u: f32,
    v: f32,
}

impl From<Screen> for TlVertex {
    fn from(vertex: Screen) -> Self {
        Self {
            x: vertex.x,
            y: vertex.y,
            z: vertex.z,
            rhw: vertex.rhw,
            color: vertex.color,
            specular: 0,
            u: vertex.u,
            v: vertex.v,
        }
    }
}

/// D3DVERTEX
#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    u: f32,
    v: f32,
}

/// D3DMATERIAL
#[repr(C)]
pub(crate) struct Material {
    pub(crate) size: u32,
    pub(crate) diffuse: [f32; 4],
    pub(crate) ambient: [f32; 4],
    pub(crate) specular: [f32; 4],
    pub(crate) emissive: [f32; 4],
    pub(crate) power: f32,
    pub(crate) texture: u32,
    pub(crate) ramp_size: u32,
}

/// D3DLIGHT2
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Light2 {
    pub(crate) size: u32,
    pub(crate) kind: u32,
    pub(crate) color: [f32; 4],
    pub(crate) position: [f32; 3],
    pub(crate) direction: [f32; 3],
    pub(crate) range: f32,
    pub(crate) falloff: f32,
    pub(crate) attenuation: [f32; 3],
    pub(crate) theta: f32,
    pub(crate) phi: f32,
    pub(crate) flags: u32,
}

/// D3DVIEWPORT2
#[repr(C)]
struct Viewport2 {
    size: u32,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    clip: [f32; 4],
    min_z: f32,
    max_z: f32,
}

/// D3DRMIMAGE
#[repr(C)]
struct RmImage {
    width: i32,
    height: i32,
    aspect: [i32; 2],
    depth: i32,
    rgb: i32,
    bytes_per_line: i32,
    buffer1: *mut u8,
    buffer2: *mut u8,
    masks: [u32; 4],
    palette_size: i32,
    palette: *mut u32,
}

/// Ok for S_OK, else the call's name and its HRESULT
pub(crate) fn ok(what: &str, result: i32) -> Result<(), String> {
    let code = result as u32;
    if code == 0 {
        Ok(())
    } else {
        Err(format!("{what} failed with {code:08x}"))
    }
}

/// 0xRRGGBB as a PALETTEENTRY: red in the low byte, then green and blue
const fn entry(rgb: u32) -> u32 {
    ((rgb >> 16) & 0xFF) | (rgb & 0xFF00) | ((rgb & 0xFF) << 16)
}

/// A color scaled by a light level, per channel
pub(crate) fn lit(rgb: u32, level: [f32; 3]) -> u32 {
    [16, 8, 0]
        .iter()
        .zip(level)
        .map(|(&shift, level)| {
            let channel = ((rgb >> shift) & 0xFF) as f32 * level;
            (channel.round().min(255.0) as u32) << shift
        })
        .sum()
}

/// The four quadrant centers of the target with the palette colors, lit by a level
fn quadrants(colors: &[u32; 4], level: [f32; 3]) -> [(u32, u32, u32); 4] {
    [
        (16, 16, lit(colors[0], level)),
        (48, 16, lit(colors[1], level)),
        (16, 48, lit(colors[2], level)),
        (48, 48, lit(colors[3], level)),
    ]
}

/// A queried interface of a COM object, null when it has none
///
/// # Safety
///
/// The object is alive.
pub(crate) unsafe fn query(object: *mut Object, iid: &GUID) -> (*mut Object, i32) {
    let mut out = ptr::null_mut();
    // SAFETY: IUnknown::QueryInterface of the object
    let result = unsafe {
        call!(
            object,
            QUERY_INTERFACE,
            (*const GUID, *mut *mut Object),
            iid,
            &mut out
        )
    };
    (out, result)
}

/// A 2x2 texture of DDPF_PALETTEINDEXED8 in video memory with indices 1 to 4, its palette and its
/// IDirect3DTexture2
struct Palettized {
    surface: *mut Object,
    palette: *mut Object,
    texture: *mut Object,
}

impl Palettized {
    /// # Safety
    ///
    /// The DirectDraw object is alive.
    unsafe fn new(dd: *mut Object) -> Result<Self, String> {
        let mut desc = SurfaceDesc2 {
            flags: DDSD_CAPS | DDSD_WIDTH | DDSD_HEIGHT | DDSD_PIXELFORMAT,
            width: 2,
            height: 2,
            pixel_format: PixelFormat {
                size: size_of::<PixelFormat>() as u32,
                flags: DDPF_RGB | DDPF_PALETTEINDEXED8,
                bits: 8,
                ..PixelFormat::default()
            },
            caps: [DDSCAPS_TEXTURE | DDSCAPS_VIDEOMEMORY, 0, 0, 0],
            ..SurfaceDesc2::default()
        };
        let mut entries = [0; 256];
        for (i, &color) in PALETTE.iter().enumerate() {
            entries[i + 1] = entry(color);
        }
        // SAFETY: Methods of the DirectDraw object and the new surface and palette
        unsafe {
            let mut this = Self {
                surface: surface(dd, &mut desc),
                palette: ptr::null_mut(),
                texture: ptr::null_mut(),
            };
            if this.surface.is_null() {
                return Err("CreateSurface of the palettized texture failed".into());
            }
            let result = (|| {
                ok(
                    "CreatePalette",
                    call!(
                        dd,
                        DD_CREATE_PALETTE,
                        (u32, *const u32, *mut *mut Object, *mut c_void),
                        DDPCAPS_8BIT | DDPCAPS_ALLOW256,
                        entries.as_ptr(),
                        &mut this.palette,
                        ptr::null_mut()
                    ),
                )?;
                ok(
                    "SetPalette",
                    call!(
                        this.surface,
                        SURFACE_SET_PALETTE,
                        (*mut Object),
                        this.palette
                    ),
                )?;
                locked(this.surface, 0, |bits, pitch| {
                    for i in 0..4 {
                        *bits.add((i / 2) * pitch + i % 2) = i as u8 + 1;
                    }
                })
                .ok_or("Lock of the palettized texture failed")?;
                let (texture, result) = query(this.surface, &IID_IDIRECT3D_TEXTURE2);
                this.texture = texture;
                ok("QueryInterface IDirect3DTexture2", result)
            })();
            match result {
                Ok(()) => Ok(this),
                Err(error) => {
                    this.release();
                    Err(error)
                }
            }
        }
    }

    /// Changes palette entries 1 to 4
    ///
    /// # Safety
    ///
    /// The palette is alive.
    unsafe fn set_entries(&self, colors: &[u32; 4]) -> Result<(), String> {
        let entries = colors.map(entry);
        // SAFETY: A method of the palette, the entries live through the call
        ok("SetEntries", unsafe {
            call!(
                self.palette,
                PALETTE_SET_ENTRIES,
                (u32, u32, u32, *const u32),
                0,
                1,
                4,
                entries.as_ptr()
            )
        })
    }

    /// # Safety
    ///
    /// The objects are alive, released once.
    unsafe fn release(&self) {
        // SAFETY: The caller releases them once
        unsafe {
            for object in [self.texture, self.palette, self.surface] {
                Object::release(object);
            }
        }
    }
}

pub(crate) struct Test {
    pub(crate) dd: *mut Object,
    pub(crate) target: *mut Object,
    zbuffer: *mut Object,
    d3d: *mut Object,
    device: *mut Object,
    device2: *mut Object,
    pub(crate) viewport: *mut Object,
    pub(crate) bpp: u32,
}

/// A target of the display format in video memory
///
/// # Safety
///
/// The DirectDraw 4 object is alive.
unsafe fn target(dd: *mut Object) -> *mut Object {
    let mut desc = SurfaceDesc2 {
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
    // SAFETY: The caller's DirectDraw object
    unsafe { surface(dd, &mut desc) }
}

/// DirectDraw 4 through DirectDraw's first interface, like DirectX 6 programs
///
/// # Safety
///
/// The window is ours.
unsafe fn direct_draw(hwnd: HWND) -> Result<(*mut Object, *mut Object), String> {
    let mut dd = ptr::null_mut();
    // SAFETY: COM calls on the new DirectDraw object
    unsafe {
        ok(
            "DirectDrawCreate",
            DirectDrawCreate(ptr::null(), &mut dd, ptr::null_mut()),
        )?;
        call!(
            dd,
            DD_SET_COOPERATIVE_LEVEL,
            (HWND, u32),
            hwnd,
            DDSCL_NORMAL
        );
        let (dd4, result) = query(dd, &IID_IDIRECTDRAW4);
        if let Err(error) = ok("QueryInterface IDirectDraw4", result) {
            Object::release(dd);
            return Err(error);
        }
        Ok((dd, dd4))
    }
}

impl Test {
    /// Clears the target to the background and the Z buffer to far, for cases of other interfaces
    /// on the same surfaces
    ///
    /// # Safety
    ///
    /// The viewport is alive.
    pub(crate) unsafe fn clear(&self) -> Result<(), String> {
        let rect = [0, 0, SIZE, SIZE];
        // SAFETY: A method of the viewport
        ok("IDirect3DViewport3::Clear2", unsafe {
            call!(
                self.viewport,
                VIEWPORT_CLEAR2,
                (u32, *const u32, u32, u32, f32, u32),
                1,
                rect.as_ptr(),
                D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER,
                BACKGROUND,
                1.0,
                0
            )
        })
    }

    /// # Safety
    ///
    /// The device is alive.
    unsafe fn rs(&self, state: u32, value: u32) -> i32 {
        // SAFETY: A method of the device
        unsafe {
            call!(
                self.device,
                DEVICE_SET_RENDER_STATE,
                (u32, u32),
                state,
                value
            )
        }
    }

    /// # Safety
    ///
    /// The Direct3D 2 device is alive.
    unsafe fn rs2(&self, state: u32, value: u32) -> Result<(), String> {
        // SAFETY: A method of the device
        let result = unsafe {
            call!(
                self.device2,
                DEVICE2_SET_RENDER_STATE,
                (u32, u32),
                state,
                value
            )
        };
        ok(&format!("IDirect3DDevice2::SetRenderState {state}"), result)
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
    /// The device is alive.
    unsafe fn light_state(&self, state: u32, value: u32) -> Result<(), String> {
        // SAFETY: A method of the device
        ok("SetLightState", unsafe {
            call!(
                self.device,
                DEVICE_SET_LIGHT_STATE,
                (u32, u32),
                state,
                value
            )
        })
    }

    /// A pretransformed quad of white D3DTLVERTEX over the target, the texture over all of it
    ///
    /// # Safety
    ///
    /// The device is alive.
    unsafe fn draw_tl(&self, x0: f32, y0: f32, x1: f32, y1: f32, z: f32) -> Result<(), String> {
        let vertices = quad(x0, y0, x1, y1, z, 0xFFFF_FFFF).map(TlVertex::from);
        // SAFETY: A method of the device, the vertices live through the call
        ok("DrawPrimitive", unsafe {
            call!(
                self.device,
                DEVICE_DRAW_PRIMITIVE,
                (u32, u32, *const c_void, u32, u32),
                D3DPT_TRIANGLELIST,
                D3DFVF_TLVERTEX,
                vertices.as_ptr().cast(),
                vertices.len() as u32,
                0
            )
        })
    }

    /// An untransformed D3DVERTEX quad over the clip space facing the viewer, which the runtime
    /// lights, drawn indexed like LEGO Rock Raiders draws its meshes
    ///
    /// # Safety
    ///
    /// The device is alive.
    unsafe fn draw_lit(&self) -> Result<(), String> {
        let v = |x: f32, y: f32, u: f32, v: f32| Vertex {
            position: [x, y, 0.5],
            normal: [0.0, 0.0, -1.0],
            u,
            v,
        };
        let vertices = [
            v(-1.0, 1.0, 0.0, 0.0),
            v(1.0, 1.0, 1.0, 0.0),
            v(-1.0, -1.0, 0.0, 1.0),
            v(1.0, -1.0, 1.0, 1.0),
        ];
        let indices: [u16; 6] = [0, 1, 2, 1, 3, 2];
        // SAFETY: A method of the device, the vertices and indices live through the call
        ok("DrawIndexedPrimitive", unsafe {
            call!(
                self.device,
                DEVICE_DRAW_INDEXED_PRIMITIVE,
                (u32, u32, *const c_void, u32, *const u16, u32, u32),
                D3DPT_TRIANGLELIST,
                D3DFVF_VERTEX,
                vertices.as_ptr().cast(),
                vertices.len() as u32,
                indices.as_ptr(),
                indices.len() as u32,
                0
            )
        })
    }

    /// Binds a texture by its IDirect3DTexture2 handle with D3DRENDERSTATE_TEXTUREHANDLE and
    /// MODULATE, like Direct3D Retained Mode, on IDirect3DDevice3 or IDirect3DDevice2
    ///
    /// # Safety
    ///
    /// The device and texture are alive.
    unsafe fn bind_handle_on(&self, texture: &Palettized, device2: bool) -> Result<(), String> {
        let mut handle = 0_u32;
        // SAFETY: Methods of the texture and the device
        unsafe {
            ok(
                "IDirect3DTexture2::GetHandle",
                call!(
                    texture.texture,
                    TEXTURE_GET_HANDLE,
                    (*mut Object, *mut u32),
                    self.device2,
                    &mut handle
                ),
            )?;
            for (state, value) in [
                (RS_TEXTUREHANDLE, handle),
                (RS_TEXTUREMAPBLEND, D3DTBLEND_MODULATE),
            ] {
                if device2 {
                    self.rs2(state, value)?;
                } else {
                    ok(&format!("SetRenderState {state}"), self.rs(state, value))?;
                }
            }
        }
        Ok(())
    }

    /// # Safety
    ///
    /// The device and texture are alive.
    unsafe fn bind_handle(&self, texture: &Palettized) -> Result<(), String> {
        // SAFETY: The caller's
        unsafe { self.bind_handle_on(texture, false) }
    }

    /// # Safety
    ///
    /// The device and texture are alive.
    unsafe fn bind_handle2(&self, texture: &Palettized) -> Result<(), String> {
        // SAFETY: The caller's
        unsafe { self.bind_handle_on(texture, true) }
    }

    /// Binds a texture with SetTexture and modulates it with the diffuse color in stage 0
    ///
    /// # Safety
    ///
    /// The device and texture are alive.
    unsafe fn bind_stage(&self, texture: &Palettized) -> Result<(), String> {
        // SAFETY: Methods of the device
        unsafe {
            ok(
                "SetTexture",
                call!(
                    self.device,
                    DEVICE_SET_TEXTURE,
                    (u32, *mut Object),
                    0,
                    texture.texture
                ),
            )?;
            self.tss(0, TSS_COLOROP, TOP_MODULATE);
            self.tss(0, TSS_COLORARG1, TA_TEXTURE);
            self.tss(0, TSS_COLORARG2, TA_DIFFUSE);
        }
        Ok(())
    }

    /// Fills the Z buffer through DirectDraw
    ///
    /// # Safety
    ///
    /// The Z buffer is alive.
    unsafe fn depth_fill(&self, depth: u32) -> Result<(), String> {
        // DDBLTFX: its size, then dwFillDepth in the union of word 20
        let mut fx = [0_u32; 25];
        fx[0] = size_of_val(&fx) as u32;
        fx[20] = depth;
        // SAFETY: A method of the Z buffer, the effects live through the call
        ok("Blt DDBLT_DEPTHFILL", unsafe {
            call!(
                self.zbuffer,
                SURFACE_BLT,
                (*const c_void, *mut Object, *const c_void, u32, *mut u32),
                ptr::null(),
                ptr::null_mut(),
                ptr::null(),
                DDBLT_DEPTHFILL | DDBLT_WAIT,
                fx.as_mut_ptr()
            )
        })
    }

    /// Clears the target and the Z buffer, or fills the Z buffer through DirectDraw, draws a case
    /// in a scene and checks pixels of the target against colors
    ///
    /// # Safety
    ///
    /// The device is alive.
    unsafe fn case(
        &self,
        report: &mut Report,
        name: &str,
        depth_fill: Option<u32>,
        draw: impl FnOnce(&Self) -> Result<(), String>,
        expected: &[(u32, u32, u32)],
        tolerance: u32,
    ) {
        // SAFETY: Methods of the device, its viewport and its target
        let result = unsafe {
            self.rs(RS_ZENABLE, 1);
            self.rs(RS_ZWRITEENABLE, 1);
            self.rs(RS_CULLMODE, 1);
            self.rs(RS_COLORKEYENABLE, 0);
            // Legacy texture blending like Retained Mode, MODULATE without a texture draws the
            // diffuse color. Texture stage states replace it at the driver, and the runtime drops
            // render states that don't change, so DECAL first sends MODULATE again. The runtime
            // keeps SetTexture and TEXTUREHANDLE apart, both unbind
            call!(
                self.device,
                DEVICE_SET_TEXTURE,
                (u32, *mut Object),
                0,
                ptr::null_mut()
            );
            self.rs(RS_TEXTUREHANDLE, 0);
            self.rs(RS_TEXTUREMAPBLEND, D3DTBLEND_DECAL);
            self.rs(RS_TEXTUREMAPBLEND, D3DTBLEND_MODULATE);
            let _ = self.light_state(D3DLIGHTSTATE_AMBIENT, 0);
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
            let rect = [0, 0, SIZE, SIZE];
            let flags = if depth_fill.is_some() {
                D3DCLEAR_TARGET
            } else {
                D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER
            };
            ok(
                "IDirect3DViewport3::Clear2",
                call!(
                    self.viewport,
                    VIEWPORT_CLEAR2,
                    (u32, *const u32, u32, u32, f32, u32),
                    1,
                    rect.as_ptr(),
                    flags,
                    BACKGROUND,
                    1.0,
                    0
                ),
            )
            .and_then(|()| depth_fill.map_or(Ok(()), |depth| self.depth_fill(depth)))
            .and_then(|()| {
                ok("BeginScene", call!(self.device, DEVICE_BEGIN_SCENE, ()))?;
                let drawn = draw(self);
                let ended = ok("EndScene", call!(self.device, DEVICE_END_SCENE, ()));
                drawn.and(ended)
            })
            .and_then(|()| compare(self.target, self.bpp, expected, tolerance))
        };
        report.check(&format!("{} bpp Direct3D 6 {name}", self.bpp), result);
    }

    /// Lights of the DirectX 6 API on the viewport for a draw: a white material, the ambient
    /// level and the lights, removed again after
    ///
    /// # Safety
    ///
    /// The device is alive.
    unsafe fn with_lights(
        &self,
        lights: &[Light2],
        draw: impl FnOnce(&Self) -> Result<(), String>,
    ) -> Result<(), String> {
        // SAFETY: Methods of Direct3D, the device and the new material and lights
        unsafe {
            let mut material = ptr::null_mut();
            ok(
                "CreateMaterial",
                call!(
                    self.d3d,
                    D3D_CREATE_MATERIAL,
                    (*mut *mut Object, *mut c_void),
                    &mut material,
                    ptr::null_mut()
                ),
            )?;
            let mut created = Vec::new();
            let result = (|| {
                let white = [1.0; 4];
                let data = Material {
                    size: size_of::<Material>() as u32,
                    diffuse: white,
                    ambient: white,
                    specular: [0.0; 4],
                    emissive: [0.0; 4],
                    power: 0.0,
                    texture: 0,
                    ramp_size: 0,
                };
                ok(
                    "IDirect3DMaterial3::SetMaterial",
                    call!(material, MATERIAL_SET_MATERIAL, (*const Material), &data),
                )?;
                let mut handle = 0_u32;
                ok(
                    "IDirect3DMaterial3::GetHandle",
                    call!(
                        material,
                        MATERIAL_GET_HANDLE,
                        (*mut Object, *mut u32),
                        self.device,
                        &mut handle
                    ),
                )?;
                self.light_state(D3DLIGHTSTATE_MATERIAL, handle)?;
                self.light_state(D3DLIGHTSTATE_AMBIENT, AMBIENT)?;
                for data in lights {
                    let mut light = ptr::null_mut();
                    ok(
                        "CreateLight",
                        call!(
                            self.d3d,
                            D3D_CREATE_LIGHT,
                            (*mut *mut Object, *mut c_void),
                            &mut light,
                            ptr::null_mut()
                        ),
                    )?;
                    created.push(light);
                    ok(
                        "IDirect3DLight::SetLight",
                        call!(light, LIGHT_SET_LIGHT, (*const Light2), data),
                    )?;
                    ok(
                        "IDirect3DViewport3::AddLight",
                        call!(self.viewport, VIEWPORT_ADD_LIGHT, (*mut Object), light),
                    )?;
                }
                draw(self)
            })();
            for light in created {
                call!(self.viewport, VIEWPORT_DELETE_LIGHT, (*mut Object), light);
                Object::release(light);
            }
            let _ = self.light_state(D3DLIGHTSTATE_MATERIAL, 0);
            Object::release(material);
            result
        }
    }
}

/// # Safety
///
/// The window is ours.
unsafe fn open(hwnd: HWND, bpp: u32) -> Result<Test, String> {
    // SAFETY: COM calls on objects created here, released by close
    unsafe {
        let (dd, dd4) = direct_draw(hwnd)?;
        let mut test = Test {
            dd: dd4,
            target: ptr::null_mut(),
            zbuffer: ptr::null_mut(),
            d3d: ptr::null_mut(),
            device: ptr::null_mut(),
            device2: ptr::null_mut(),
            viewport: ptr::null_mut(),
            bpp,
        };
        // DirectDraw 4 keeps its first interface alive
        Object::release(dd);
        let result = (|| {
            test.target = target(test.dd);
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
                return Err("CreateSurface failed".to_string());
            }
            ok(
                "AddAttachedSurface",
                call!(
                    test.target,
                    SURFACE_ADD_ATTACHED_SURFACE,
                    (*mut Object),
                    test.zbuffer
                ),
            )?;
            let (d3d, result) = query(test.dd, &IID_IDIRECT3D3);
            test.d3d = d3d;
            ok("QueryInterface IDirect3D3", result)?;
            ok(
                "IDirect3D3::CreateDevice",
                call!(
                    test.d3d,
                    D3D_CREATE_DEVICE,
                    (*const GUID, *mut Object, *mut *mut Object, *mut c_void),
                    &IID_IDIRECT3D_HAL_DEVICE,
                    test.target,
                    &mut test.device,
                    ptr::null_mut()
                ),
            )?;
            let (device2, result) = query(test.device, &IID_IDIRECT3D_DEVICE2);
            test.device2 = device2;
            ok("QueryInterface IDirect3DDevice2", result)?;
            ok(
                "CreateViewport",
                call!(
                    test.d3d,
                    D3D_CREATE_VIEWPORT,
                    (*mut *mut Object, *mut c_void),
                    &mut test.viewport,
                    ptr::null_mut()
                ),
            )?;
            ok(
                "AddViewport",
                call!(
                    test.device,
                    DEVICE_ADD_VIEWPORT,
                    (*mut Object),
                    test.viewport
                ),
            )?;
            let viewport = Viewport2 {
                size: size_of::<Viewport2>() as u32,
                x: 0,
                y: 0,
                width: SIZE,
                height: SIZE,
                clip: [-1.0, 1.0, 2.0, 2.0],
                min_z: 0.0,
                max_z: 1.0,
            };
            ok(
                "SetViewport2",
                call!(
                    test.viewport,
                    VIEWPORT_SET_VIEWPORT2,
                    (*const Viewport2),
                    &viewport
                ),
            )?;
            ok(
                "SetCurrentViewport",
                call!(
                    test.device,
                    DEVICE_SET_CURRENT_VIEWPORT,
                    (*mut Object),
                    test.viewport
                ),
            )
        })();
        match result {
            Ok(()) => Ok(test),
            Err(error) => {
                close(&test);
                Err(error)
            }
        }
    }
}

/// # Safety
///
/// The test's objects are alive.
unsafe fn close(test: &Test) {
    // SAFETY: Released once, children before what made them
    unsafe {
        for object in [
            test.viewport,
            test.device2,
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
    let full = [1.0; 3];
    // SAFETY: Each case uses the test's device and its own textures
    unsafe {
        test.case(
            report,
            "clear",
            None,
            |_| Ok(()),
            &[(10, 10, BACKGROUND)],
            4,
        );

        // Palettized textures, through a texture handle like Retained Mode and through SetTexture,
        // drawn before and after their palette changes
        type Bind = unsafe fn(&Test, &Palettized) -> Result<(), String>;
        for (how, bind) in [
            ("TEXTUREHANDLE", Test::bind_handle as Bind),
            (
                "TEXTUREHANDLE of IDirect3DDevice2",
                Test::bind_handle2 as Bind,
            ),
            ("SetTexture", Test::bind_stage as Bind),
        ] {
            let texture = match Palettized::new(test.dd) {
                Ok(texture) => texture,
                Err(error) => {
                    report.check(
                        &format!("{} bpp Direct3D 6 palettized texture", test.bpp),
                        Err(error),
                    );
                    continue;
                }
            };
            let mut handle = 0_u32;
            call!(
                texture.texture,
                TEXTURE_GET_HANDLE,
                (*mut Object, *mut u32),
                test.device2,
                &mut handle
            );
            report.log(&format!(
                "{} bpp IDirect3DTexture2::GetHandle gives {handle:08x}",
                test.bpp
            ));
            // The draw of texture handles like DirectX 6 games make it, for the replay tests
            let capture = how == "TEXTUREHANDLE" && test.bpp == 16;
            if capture {
                report.capture(Some("d3d6-texturehandle"));
            }
            test.case(
                report,
                &format!("palettized texture through {how}"),
                None,
                |t| {
                    bind(t, &texture)?;
                    t.draw_tl(0.0, 0.0, s, s, 0.5)
                },
                &quadrants(&PALETTE, full),
                10,
            );
            if capture {
                report.capture(None);
            }
            test.case(
                report,
                &format!("palettized texture through {how} after SetEntries"),
                None,
                |t| {
                    texture.set_entries(&CHANGED)?;
                    bind(t, &texture)?;
                    t.draw_tl(0.0, 0.0, s, s, 0.5)
                },
                &quadrants(&CHANGED, full),
                10,
            );
            texture.release();
        }

        // Lights of the DirectX 6 API on an untransformed quad facing the viewer at z 0.5
        let ambient = AMBIENT_LEVEL;
        let directional = Light2 {
            size: size_of::<Light2>() as u32,
            kind: LIGHT_DIRECTIONAL,
            color: [0.75, 0.5, 0.25, 1.0],
            direction: [0.0, 0.0, 1.0],
            flags: D3DLIGHT_ACTIVE,
            ..Light2::default()
        };
        test.case(
            report,
            "directional light",
            None,
            |t| t.with_lights(&[directional], |t| t.draw_lit()),
            &[(
                32,
                32,
                lit(0xFF_FFFF, [0.75 + ambient, 0.5 + ambient, 0.25 + ambient]),
            )],
            LIT_TOLERANCE,
        );
        // Behind the quad, a cone that holds its corners: N.L is 2 / sqrt(6) at every corner
        let spot = Light2 {
            size: size_of::<Light2>() as u32,
            kind: D3DLIGHT_SPOT,
            color: [1.0, 0.5, 0.25, 1.0],
            position: [0.0, 0.0, -1.5],
            direction: [0.0, 0.0, 1.0],
            range: 100.0,
            falloff: 1.0,
            attenuation: [1.0, 0.0, 0.0],
            theta: 1.5,
            phi: 2.0,
            flags: D3DLIGHT_ACTIVE,
        };
        let dot = 2.0 / 6.0_f32.sqrt();
        test.case(
            report,
            "spot light",
            None,
            |t| t.with_lights(&[spot], |t| t.draw_lit()),
            &[(
                32,
                32,
                lit(
                    0xFF_FFFF,
                    [dot + ambient, 0.5 * dot + ambient, 0.25 * dot + ambient],
                ),
            )],
            LIT_TOLERANCE,
        );
        let grey = Light2 {
            color: [0.75, 0.75, 0.75, 1.0],
            ..directional
        };
        match Palettized::new(test.dd) {
            Ok(texture) => {
                test.case(
                    report,
                    "lit palettized texture through TEXTUREHANDLE",
                    None,
                    |t| {
                        t.bind_handle(&texture)?;
                        t.with_lights(&[grey], |t| t.draw_lit())
                    },
                    &quadrants(&PALETTE, [0.75 + ambient; 3]),
                    LIT_TOLERANCE,
                );
                texture.release();
            }
            Err(error) => report.check(
                &format!("{} bpp Direct3D 6 lit palettized texture", test.bpp),
                Err(error),
            ),
        }

        // Z buffers filled through DirectDraw: far lets draws through and keeps the depth test,
        // near hides them
        test.case(
            report,
            "depth fill far",
            Some(0xFFFF),
            |t| {
                t.draw_tl(8.0, 8.0, 56.0, 56.0, 0.3)?;
                t.draw_tl(8.0, 8.0, 32.0, 32.0, 0.6)?;
                t.draw_tl(40.0, 40.0, 56.0, 56.0, 0.1)
            },
            &[(20, 20, 0xFF_FFFF), (48, 48, 0xFF_FFFF), (4, 4, BACKGROUND)],
            10,
        );
        test.case(
            report,
            "depth fill near",
            Some(0),
            |t| t.draw_tl(8.0, 8.0, 56.0, 56.0, 0.5),
            &[(32, 32, BACKGROUND)],
            10,
        );
    }
}

/// Direct3D Retained Mode like LEGO Rock Raiders: a device from a surface on the HAL, a textured
/// quad from a mesh builder with an 8-bit palettized image, a camera with a directional, then a
/// spot light, and an ambient light of 10 of 255
///
/// # Safety
///
/// The window is ours.
unsafe fn retained(
    report: &mut Report,
    hwnd: HWND,
    bpp: u32,
    version: u32,
    device_name: &str,
    guid: Option<&GUID>,
    capture: Option<&str>,
) -> Result<(), String> {
    let name =
        |what: &str| format!("{bpp} bpp Direct3D {version} Retained Mode on {device_name} {what}");
    if capture.is_some() {
        report.capture(capture);
    }
    // Objects in order of creation, released backwards
    let mut objects: Vec<*mut Object> = Vec::new();
    // SAFETY: COM calls on the objects created here, all released at the end
    let result = unsafe {
        (|| {
            let (dd, dd4) = direct_draw(hwnd)?;
            objects.extend([dd, dd4]);
            let target4 = target(dd4);
            if target4.is_null() {
                return Err("CreateSurface failed".to_string());
            }
            objects.push(target4);
            let (target1, result) = query(target4, &IID_IDIRECTDRAWSURFACE);
            ok("QueryInterface IDirectDrawSurface", result)?;
            objects.push(target1);

            let mut rm = ptr::null_mut();
            ok("Direct3DRMCreate", Direct3DRMCreate(&mut rm))?;
            objects.push(rm);
            let api = match version {
                3 => rm,
                _ => {
                    let iid = if version == 5 {
                        &IID_IDIRECT3DRM2
                    } else {
                        &IID_IDIRECT3DRM3
                    };
                    let (api, result) = query(rm, iid);
                    ok("QueryInterface Retained Mode", result)?;
                    objects.push(api);
                    api
                }
            };
            let mut device = ptr::null_mut();
            let guid = guid.map_or(ptr::null(), ptr::from_ref);
            let result = if version == 6 {
                call!(
                    api,
                    RM_CREATE_DEVICE_FROM_SURFACE,
                    (*const GUID, *mut Object, *mut Object, u32, *mut *mut Object),
                    guid,
                    dd,
                    target1,
                    0,
                    &mut device
                )
            } else {
                call!(
                    api,
                    RM_CREATE_DEVICE_FROM_SURFACE,
                    (*const GUID, *mut Object, *mut Object, *mut *mut Object),
                    guid,
                    dd,
                    target1,
                    &mut device
                )
            };
            ok("CreateDeviceFromSurface", result)?;
            objects.push(device);
            if version == 6 {
                let mut device2 = ptr::null_mut();
                let found = call!(
                    device,
                    RM_DEVICE_GET_DIRECT3D_DEVICE2,
                    (*mut *mut Object),
                    &mut device2
                ) as u32;
                let model = call!(device, RM_DEVICE_GET_COLOR_MODEL, ()) as u32;
                report.log(&format!(
                "{bpp} bpp Retained Mode on {device_name} GetDirect3DDevice2 {found:08x}, color model {model}"
            ));
                Object::release(device2);
                let mut format = PixelFormat {
                    size: size_of::<PixelFormat>() as u32,
                    ..PixelFormat::default()
                };
                let found = call!(
                    device,
                    RM_DEVICE_FIND_PREFERRED_TEXTURE_FORMAT,
                    (u32, u32, *mut PixelFormat),
                    DDBD_8,
                    D3DRMFPTF_PALETTIZED,
                    &mut format
                ) as u32;
                let (flags, bits) = (format.flags, format.bits);
                report.log(&format!(
                "{bpp} bpp Retained Mode on {device_name} FindPreferredTextureFormat(DDBD_8, PALETTIZED) {found:08x}: flags {flags:x}, {bits} bits"
            ));
            }

            let mut scene = ptr::null_mut();
            ok(
                "CreateFrame",
                call!(
                    api,
                    RM_CREATE_FRAME,
                    (*mut Object, *mut *mut Object),
                    ptr::null_mut(),
                    &mut scene
                ),
            )?;
            objects.push(scene);
            let mut camera = ptr::null_mut();
            ok(
                "CreateFrame",
                call!(
                    api,
                    RM_CREATE_FRAME,
                    (*mut Object, *mut *mut Object),
                    scene,
                    &mut camera
                ),
            )?;
            objects.push(camera);
            // Looking along +z at the quad from 3 away, which covers the middle two thirds
            call!(
                camera,
                if version == 6 {
                    FRAME3_SET_POSITION
                } else {
                    FRAME_SET_POSITION
                },
                (*mut Object, f32, f32, f32),
                scene,
                0.0,
                0.0,
                -3.0
            );
            let channel = |shift: u32| ((BACKGROUND >> shift) & 0xFF) as f32 / 255.0;
            call!(
                scene,
                if version == 6 {
                    FRAME3_SET_SCENE_BACKGROUND_RGB
                } else {
                    FRAME_SET_SCENE_BACKGROUND_RGB
                },
                (f32, f32, f32),
                channel(16),
                channel(8),
                channel(0)
            );
            let mut viewport = ptr::null_mut();
            ok(
                "CreateViewport",
                call!(
                    api,
                    RM_CREATE_VIEWPORT,
                    (
                        *mut Object,
                        *mut Object,
                        u32,
                        u32,
                        u32,
                        u32,
                        *mut *mut Object
                    ),
                    device,
                    camera,
                    0,
                    0,
                    SIZE,
                    SIZE,
                    &mut viewport
                ),
            )?;
            objects.push(viewport);

            let mut ambient = ptr::null_mut();
            ok(
                "CreateLightRGB",
                call!(
                    api,
                    RM_CREATE_LIGHT_RGB,
                    (u32, f32, f32, f32, *mut *mut Object),
                    D3DRMLIGHT_AMBIENT,
                    AMBIENT_LEVEL,
                    AMBIENT_LEVEL,
                    AMBIENT_LEVEL,
                    &mut ambient
                ),
            )?;
            objects.push(ambient);
            ok(
                "AddLight",
                call!(scene, FRAME_ADD_LIGHT, (*mut Object), ambient),
            )?;
            let level = 0.6;
            let mut light = ptr::null_mut();
            ok(
                "CreateLightRGB",
                call!(
                    api,
                    RM_CREATE_LIGHT_RGB,
                    (u32, f32, f32, f32, *mut *mut Object),
                    D3DRMLIGHT_DIRECTIONAL,
                    level,
                    level,
                    level,
                    &mut light
                ),
            )?;
            objects.push(light);
            ok(
                "AddLight",
                call!(camera, FRAME_ADD_LIGHT, (*mut Object), light),
            )?;

            // An 8x8 image of 4x4 blocks of palette indices 1 to 4
            let mut pixels = [0_u8; 64];
            for (i, pixel) in pixels.iter_mut().enumerate() {
                *pixel = 1 + (i % 8 / 4 + i / 32 * 2) as u8;
            }
            let mut palette = [0_u32; 5];
            for (i, &color) in PALETTE.iter().enumerate() {
                palette[i + 1] = entry(color);
            }
            let mut image = RmImage {
                width: 8,
                height: 8,
                aspect: [1, 1],
                depth: 8,
                rgb: 0,
                bytes_per_line: 8,
                buffer1: pixels.as_mut_ptr(),
                buffer2: ptr::null_mut(),
                masks: [0; 4],
                palette_size: palette.len() as i32,
                palette: palette.as_mut_ptr(),
            };
            let mut texture = ptr::null_mut();
            ok(
                "CreateTexture",
                call!(
                    api,
                    RM_CREATE_TEXTURE,
                    (*mut RmImage, *mut *mut Object),
                    &mut image,
                    &mut texture
                ),
            )?;
            objects.push(texture);
            let mut builder = ptr::null_mut();
            ok(
                "CreateMeshBuilder",
                call!(
                    api,
                    RM_CREATE_MESH_BUILDER,
                    (*mut *mut Object),
                    &mut builder
                ),
            )?;
            objects.push(builder);
            // Clockwise from the top left as the camera sees it, the normal towards the camera
            let vertices: [[f32; 3]; 4] = [
                [-1.0, 1.0, 0.0],
                [1.0, 1.0, 0.0],
                [1.0, -1.0, 0.0],
                [-1.0, -1.0, 0.0],
            ];
            let normals: [[f32; 3]; 1] = [[0.0, 0.0, -1.0]];
            let faces: [u32; 10] = [4, 0, 0, 1, 0, 2, 0, 3, 0, 0];
            ok(
                "AddFaces",
                call!(
                    builder,
                    BUILDER_ADD_FACES,
                    (
                        u32,
                        *const [f32; 3],
                        u32,
                        *const [f32; 3],
                        *const u32,
                        *mut c_void
                    ),
                    4,
                    vertices.as_ptr(),
                    1,
                    normals.as_ptr(),
                    faces.as_ptr(),
                    ptr::null_mut()
                ),
            )?;
            for (i, (u, v)) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
                .into_iter()
                .enumerate()
            {
                call!(
                    builder,
                    BUILDER_SET_TEXTURE_COORDINATES,
                    (u32, f32, f32),
                    i as u32,
                    u,
                    v
                );
            }
            let render = || -> Result<(), String> {
                let cleared = if version == 6 {
                    call!(viewport, RM_VIEWPORT_CLEAR, (u32), D3DRMCLEAR_ALL)
                } else {
                    call!(viewport, RM_VIEWPORT_CLEAR, ())
                };
                ok("Clear", cleared)?;
                ok(
                    "Render",
                    call!(viewport, RM_VIEWPORT_RENDER, (*mut Object), scene),
                )?;
                ok("Update", call!(device, RM_DEVICE_UPDATE, ()))
            };
            // What renders: the lit scene without the quad, then the quad without its texture
            let empty = render().err().unwrap_or_else(|| "ok".into());
            ok(
                "AddVisual",
                call!(scene, FRAME_ADD_VISUAL, (*mut Object), builder),
            )?;
            let untextured = render().err().unwrap_or_else(|| "ok".into());
            report.log(&format!(
                "{bpp} bpp Retained Mode on {device_name} renders an empty scene: {empty}, an untextured quad: {untextured}"
            ));
            ok(
                "SetTexture",
                call!(builder, BUILDER_SET_TEXTURE, (*mut Object), texture),
            )?;

            // The quad covers 64 * (1/2 +- 1/3), the quadrant centers lie at +-0.5
            let points = |level: f32| {
                let level = [level + AMBIENT_LEVEL; 3];
                [
                    (21, 21, lit(PALETTE[0], level)),
                    (43, 21, lit(PALETTE[1], level)),
                    (21, 43, lit(PALETTE[2], level)),
                    (43, 43, lit(PALETTE[3], level)),
                    (4, 4, BACKGROUND),
                ]
            };
            report.check(
                &name("directional light"),
                render().and_then(|()| compare(target4, bpp, &points(level), 24)),
            );

            // A spot light on the camera with a cone that holds the corners, at sqrt(2) / 3 rad
            call!(light, RM_LIGHT_SET_TYPE, (u32), D3DRMLIGHT_SPOT);
            call!(light, RM_LIGHT_SET_UMBRA, (f32), 1.0);
            call!(light, RM_LIGHT_SET_PENUMBRA, (f32), 1.2);
            let dot = 3.0 / 11.0_f32.sqrt();
            report.check(
                &name("spot light"),
                render().and_then(|()| compare(target4, bpp, &points(level * dot), 24)),
            );
            Ok(())
        })()
    };
    // Keep the rendered target available for replay. Teardown releases it.
    if capture.is_some() {
        report.capture(None);
    }
    // SAFETY: Each object was created once above
    unsafe {
        for &object in objects.iter().rev() {
            Object::release(object);
        }
    }
    result
}

/// DirectX 5 uses a vertex type enum and translates WRAPU into the DP2 wrap state.
///
/// # Safety
///
/// The test's devices and target are alive.
unsafe fn d3d5_wrapping(report: &mut Report, test: &Test) {
    let s = SIZE as f32;
    let vertices = quad(0.0, 0.0, s, s, 0.5, 0xFFFF_FFFF).map(|vertex| TlVertex {
        u: 0.875 - vertex.u * 0.75,
        v: 0.25,
        ..TlVertex::from(vertex)
    });
    // SAFETY: Methods of the test's devices, with live vertices and texture
    let result = unsafe {
        (|| {
            let texture = Palettized::new(test.dd)?;
            test.clear()?;
            test.bind_handle2(&texture)?;
            test.rs2(RS_CULLMODE, 1)?;
            test.rs2(RS_ZENABLE, 0)?;
            test.rs2(RS_WRAPU, 1)?;
            let drawn = (|| {
                ok(
                    "IDirect3DDevice2::BeginScene",
                    call!(test.device2, DEVICE2_BEGIN_SCENE, ()),
                )?;
                let drawn = ok(
                    "IDirect3DDevice2::DrawPrimitive",
                    call!(
                        test.device2,
                        DEVICE2_DRAW_PRIMITIVE,
                        (u32, u32, *const c_void, u32, u32),
                        D3DPT_TRIANGLELIST,
                        D3DVT_TLVERTEX,
                        vertices.as_ptr().cast(),
                        vertices.len() as u32,
                        0
                    ),
                );
                let ended = ok(
                    "IDirect3DDevice2::EndScene",
                    call!(test.device2, DEVICE2_END_SCENE, ()),
                );
                drawn.and(ended)?;
                compare(
                    test.target,
                    test.bpp,
                    &[(16, 16, PALETTE[1]), (48, 48, PALETTE[0])],
                    10,
                )
            })();
            drawn.and(test.rs2(RS_WRAPU, 0))
        })()
    };
    report.check(
        &format!("{} bpp Direct3D 5 palettized U wrap", test.bpp),
        result,
    );
}

pub fn run(report: &mut Report, bpp: u32) {
    let hwnd = create_window(SIZE as i32, SIZE as i32);
    settle();
    // SAFETY: The window is ours, the test's objects live until close
    match unsafe { open(hwnd, bpp) } {
        // SAFETY: The device lives until close
        Ok(test) => unsafe {
            let code = test.rs(RS_TEXTUREHANDLE, 0) as u32;
            report.log(&format!(
                "{bpp} bpp IDirect3DDevice3::SetRenderState(TEXTUREHANDLE) returns {code:08x}"
            ));
            // D3DDEVICEDESC of DirectX 6: its size, flags, color model and device caps first
            let (mut hal, mut hel) = ([0_u32; 63], [0_u32; 63]);
            hal[0] = size_of_val(&hal) as u32;
            hel[0] = size_of_val(&hel) as u32;
            let code = call!(
                test.device,
                DEVICE_GET_CAPS,
                (*mut u32, *mut u32),
                hal.as_mut_ptr(),
                hel.as_mut_ptr()
            ) as u32;
            let ([_, flags, model, caps, ..], [_, _, hel_model, ..]) = (hal, hel);
            report.log(&format!(
                "{bpp} bpp IDirect3DDevice3::GetCaps {code:08x}: HAL flags {flags:x}, color model {model}, device caps {caps:x}, HEL color model {hel_model}"
            ));
            if bpp == 16 {
                report.capture(Some("d3d5-wrap"));
            }
            d3d5_wrapping(report, &test);
            if bpp == 16 {
                report.capture(None);
            }
            cases(report, &test);
            // Retained Mode draws through Direct3D 3's execute buffers, on the same surfaces
            crate::d3d3::run(report, &test);
            close(&test);
        },
        Err(error) => report.check(&format!("{bpp} bpp Direct3D 6 device"), Err(error)),
    }
    // The HAL like LEGO Rock Raiders, the device Retained Mode picks itself and its software
    // rasterizer for comparison
    for (version, device, guid, capture) in [
        (
            3,
            "the HAL",
            Some(&IID_IDIRECT3D_HAL_DEVICE),
            Some("d3d3-retained"),
        ),
        (
            5,
            "the HAL",
            Some(&IID_IDIRECT3D_HAL_DEVICE),
            Some("d3d5-retained"),
        ),
        (
            6,
            "the HAL",
            Some(&IID_IDIRECT3D_HAL_DEVICE),
            Some("d3d6-retained"),
        ),
        (6, "its default device", None, None),
        (
            6,
            "the RGB emulation",
            Some(&IID_IDIRECT3D_RGB_DEVICE),
            None,
        ),
    ] {
        let capture = capture.filter(|_| bpp == 16);
        // SAFETY: The window is ours
        if let Err(error) = unsafe { retained(report, hwnd, bpp, version, device, guid, capture) } {
            report.check(
                &format!("{bpp} bpp Direct3D {version} Retained Mode on {device}"),
                Err(error),
            );
        }
    }
    // SAFETY: The test's own window
    unsafe { destroy_window(hwnd) };
    settle();
}
