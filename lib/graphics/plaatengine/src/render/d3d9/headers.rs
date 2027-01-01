/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The declarations of `d3d9.h` and `winuser.h` the backend uses. The interfaces list the
//! methods it calls at their place in the table, the others as padding.

#![allow(non_snake_case, clippy::upper_case_acronyms, dead_code)]

use std::ffi::c_void;

use windows_core::raw::IUnknownVtbl;

pub(crate) type HWND = *mut c_void;
pub(crate) type HRESULT = i32;

pub(crate) const D3D_SDK_VERSION: u32 = 32;
pub(crate) const D3DADAPTER_DEFAULT: u32 = 0;
pub(crate) const D3DDEVTYPE_HAL: u32 = 1;
pub(crate) const D3DCREATE_FPU_PRESERVE: u32 = 0x2;
pub(crate) const D3DCREATE_SOFTWARE_VERTEXPROCESSING: u32 = 0x20;
pub(crate) const D3DFMT_UNKNOWN: u32 = 0;
pub(crate) const D3DFMT_A8R8G8B8: u32 = 21;
pub(crate) const D3DFMT_D24X8: u32 = 77;
pub(crate) const D3DFMT_D16: u32 = 80;
pub(crate) const D3DFMT_INDEX16: u32 = 101;
pub(crate) const D3DFMT_INDEX32: u32 = 102;
pub(crate) const D3DPOOL_MANAGED: u32 = 1;
pub(crate) const D3DSWAPEFFECT_DISCARD: u32 = 1;
pub(crate) const D3DPRESENT_INTERVAL_IMMEDIATE: u32 = 0x8000_0000;
pub(crate) const D3DCLEAR_TARGET: u32 = 0x1;
pub(crate) const D3DCLEAR_ZBUFFER: u32 = 0x2;
pub(crate) const D3DFVF_XYZ: u32 = 0x2;
pub(crate) const D3DFVF_NORMAL: u32 = 0x10;
pub(crate) const D3DFVF_DIFFUSE: u32 = 0x40;
pub(crate) const D3DFVF_TEX1: u32 = 0x100;
pub(crate) const D3DPT_TRIANGLELIST: u32 = 4;
pub(crate) const D3DERR_DEVICENOTRESET: HRESULT = 0x8876_0869_u32 as HRESULT;
pub(crate) const D3DTS_VIEW: u32 = 2;
pub(crate) const D3DTS_PROJECTION: u32 = 3;
pub(crate) const D3DTS_WORLD: u32 = 256;
pub(crate) const D3DLIGHT_POINT: u32 = 1;
pub(crate) const D3DLIGHT_DIRECTIONAL: u32 = 3;

// D3DRENDERSTATETYPE and its values
pub(crate) const D3DRS_ZENABLE: u32 = 7;
pub(crate) const D3DRS_ZWRITEENABLE: u32 = 14;
pub(crate) const D3DRS_ALPHATESTENABLE: u32 = 15;
pub(crate) const D3DRS_SRCBLEND: u32 = 19;
pub(crate) const D3DRS_DESTBLEND: u32 = 20;
pub(crate) const D3DRS_CULLMODE: u32 = 22;
pub(crate) const D3DRS_ZFUNC: u32 = 23;
pub(crate) const D3DRS_ALPHAREF: u32 = 24;
pub(crate) const D3DRS_ALPHAFUNC: u32 = 25;
pub(crate) const D3DRS_ALPHABLENDENABLE: u32 = 27;
pub(crate) const D3DRS_FOGENABLE: u32 = 28;
pub(crate) const D3DRS_FOGCOLOR: u32 = 34;
pub(crate) const D3DRS_FOGTABLEMODE: u32 = 35;
pub(crate) const D3DRS_FOGSTART: u32 = 36;
pub(crate) const D3DRS_FOGEND: u32 = 37;
pub(crate) const D3DRS_RANGEFOGENABLE: u32 = 48;
pub(crate) const D3DRS_TEXTUREFACTOR: u32 = 60;
pub(crate) const D3DRS_LIGHTING: u32 = 137;
pub(crate) const D3DRS_AMBIENT: u32 = 139;
pub(crate) const D3DRS_FOGVERTEXMODE: u32 = 140;
pub(crate) const D3DRS_COLORVERTEX: u32 = 141;
pub(crate) const D3DRS_NORMALIZENORMALS: u32 = 143;
pub(crate) const D3DRS_DIFFUSEMATERIALSOURCE: u32 = 145;
pub(crate) const D3DRS_AMBIENTMATERIALSOURCE: u32 = 147;
pub(crate) const D3DCULL_NONE: u32 = 1;
pub(crate) const D3DCULL_CCW: u32 = 3;
pub(crate) const D3DCMP_LESSEQUAL: u32 = 4;
pub(crate) const D3DCMP_GREATEREQUAL: u32 = 7;
pub(crate) const D3DBLEND_ONE: u32 = 2;
pub(crate) const D3DBLEND_SRCALPHA: u32 = 5;
pub(crate) const D3DBLEND_INVSRCALPHA: u32 = 6;
pub(crate) const D3DFOG_NONE: u32 = 0;
pub(crate) const D3DFOG_LINEAR: u32 = 3;
pub(crate) const D3DMCS_COLOR1: u32 = 1;

// D3DTEXTURESTAGESTATETYPE, D3DSAMPLERSTATETYPE and their values
pub(crate) const D3DTSS_COLOROP: u32 = 1;
pub(crate) const D3DTSS_COLORARG1: u32 = 2;
pub(crate) const D3DTSS_COLORARG2: u32 = 3;
pub(crate) const D3DTSS_ALPHAOP: u32 = 4;
pub(crate) const D3DTSS_ALPHAARG1: u32 = 5;
pub(crate) const D3DTSS_ALPHAARG2: u32 = 6;
pub(crate) const D3DTSS_TEXTURETRANSFORMFLAGS: u32 = 24;
pub(crate) const D3DTOP_DISABLE: u32 = 1;
pub(crate) const D3DTOP_MODULATE: u32 = 4;
pub(crate) const D3DTA_DIFFUSE: u32 = 0;
pub(crate) const D3DTA_CURRENT: u32 = 1;
pub(crate) const D3DTA_TEXTURE: u32 = 2;
pub(crate) const D3DTA_TFACTOR: u32 = 3;
pub(crate) const D3DTTFF_COUNT2: u32 = 2;
pub(crate) const D3DTS_TEXTURE0: u32 = 16;
pub(crate) const D3DSAMP_ADDRESSU: u32 = 1;
pub(crate) const D3DSAMP_ADDRESSV: u32 = 2;
pub(crate) const D3DSAMP_MAGFILTER: u32 = 5;
pub(crate) const D3DSAMP_MINFILTER: u32 = 6;
pub(crate) const D3DTADDRESS_WRAP: u32 = 1;
pub(crate) const D3DTADDRESS_CLAMP: u32 = 3;
pub(crate) const D3DTEXF_POINT: u32 = 1;
pub(crate) const D3DTEXF_LINEAR: u32 = 2;

#[repr(C)]
#[derive(Default)]
pub(crate) struct RECT {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

#[repr(C)]
pub(crate) struct D3DPRESENT_PARAMETERS {
    pub(crate) BackBufferWidth: u32,
    pub(crate) BackBufferHeight: u32,
    pub(crate) BackBufferFormat: u32,
    pub(crate) BackBufferCount: u32,
    pub(crate) MultiSampleType: u32,
    pub(crate) MultiSampleQuality: u32,
    pub(crate) SwapEffect: u32,
    pub(crate) hDeviceWindow: HWND,
    pub(crate) Windowed: i32,
    pub(crate) EnableAutoDepthStencil: i32,
    pub(crate) AutoDepthStencilFormat: u32,
    pub(crate) Flags: u32,
    pub(crate) FullScreen_RefreshRateInHz: u32,
    pub(crate) PresentationInterval: u32,
}

#[repr(C)]
pub(crate) struct D3DVIEWPORT9 {
    pub(crate) X: u32,
    pub(crate) Y: u32,
    pub(crate) Width: u32,
    pub(crate) Height: u32,
    pub(crate) MinZ: f32,
    pub(crate) MaxZ: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct D3DCOLORVALUE {
    pub(crate) r: f32,
    pub(crate) g: f32,
    pub(crate) b: f32,
    pub(crate) a: f32,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct D3DMATERIAL9 {
    pub(crate) Diffuse: D3DCOLORVALUE,
    pub(crate) Ambient: D3DCOLORVALUE,
    pub(crate) Specular: D3DCOLORVALUE,
    pub(crate) Emissive: D3DCOLORVALUE,
    pub(crate) Power: f32,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct D3DLIGHT9 {
    pub(crate) Type: u32,
    pub(crate) Diffuse: D3DCOLORVALUE,
    pub(crate) Specular: D3DCOLORVALUE,
    pub(crate) Ambient: D3DCOLORVALUE,
    pub(crate) Position: [f32; 3],
    pub(crate) Direction: [f32; 3],
    pub(crate) Range: f32,
    pub(crate) Falloff: f32,
    pub(crate) Attenuation0: f32,
    pub(crate) Attenuation1: f32,
    pub(crate) Attenuation2: f32,
    pub(crate) Theta: f32,
    pub(crate) Phi: f32,
}

#[repr(C)]
pub(crate) struct D3DLOCKED_RECT {
    pub(crate) Pitch: i32,
    pub(crate) pBits: *mut c_void,
}

#[repr(C)]
pub(crate) struct IDirect3D9 {
    pub(crate) vtbl: *const IDirect3D9Vtbl,
}

#[repr(C)]
pub(crate) struct IDirect3D9Vtbl {
    _base: IUnknownVtbl,
    _adapters: [usize; 13],
    pub(crate) CreateDevice: unsafe extern "system" fn(
        *mut IDirect3D9,
        u32,
        u32,
        HWND,
        u32,
        *mut D3DPRESENT_PARAMETERS,
        *mut *mut IDirect3DDevice9,
    ) -> HRESULT,
}

#[repr(C)]
pub(crate) struct IDirect3DTexture9 {
    pub(crate) vtbl: *const IDirect3DTexture9Vtbl,
}

#[repr(C)]
pub(crate) struct IDirect3DTexture9Vtbl {
    _base: IUnknownVtbl,
    // IDirect3DResource9 and IDirect3DBaseTexture9, then GetLevelDesc and GetSurfaceLevel
    _resource_to_surface_level: [usize; 16],
    pub(crate) LockRect: unsafe extern "system" fn(
        *mut IDirect3DTexture9,
        u32,
        *mut D3DLOCKED_RECT,
        *const RECT,
        u32,
    ) -> HRESULT,
    pub(crate) UnlockRect: unsafe extern "system" fn(*mut IDirect3DTexture9, u32) -> HRESULT,
}

#[repr(C)]
pub(crate) struct IDirect3DDevice9 {
    pub(crate) vtbl: *const IDirect3DDevice9Vtbl,
}

#[repr(C)]
pub(crate) struct IDirect3DDevice9Vtbl {
    _base: IUnknownVtbl,
    pub(crate) TestCooperativeLevel: unsafe extern "system" fn(*mut IDirect3DDevice9) -> HRESULT,
    _texture_memory_to_swap_chains: [usize; 12],
    pub(crate) Reset:
        unsafe extern "system" fn(*mut IDirect3DDevice9, *mut D3DPRESENT_PARAMETERS) -> HRESULT,
    pub(crate) Present: unsafe extern "system" fn(
        *mut IDirect3DDevice9,
        *const RECT,
        *const RECT,
        HWND,
        *const c_void,
    ) -> HRESULT,
    _back_buffer_to_gamma_ramp: [usize; 5],
    pub(crate) CreateTexture: unsafe extern "system" fn(
        *mut IDirect3DDevice9,
        u32,
        u32,
        u32,
        u32,
        u32,
        u32,
        *mut *mut IDirect3DTexture9,
        *mut c_void,
    ) -> HRESULT,
    _volume_texture_to_depth_stencil: [usize; 17],
    pub(crate) BeginScene: unsafe extern "system" fn(*mut IDirect3DDevice9) -> HRESULT,
    pub(crate) EndScene: unsafe extern "system" fn(*mut IDirect3DDevice9) -> HRESULT,
    pub(crate) Clear: unsafe extern "system" fn(
        *mut IDirect3DDevice9,
        u32,
        *const RECT,
        u32,
        u32,
        f32,
        u32,
    ) -> HRESULT,
    pub(crate) SetTransform:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, *const [f32; 16]) -> HRESULT,
    _get_transform_multiply_transform: [usize; 2],
    pub(crate) SetViewport:
        unsafe extern "system" fn(*mut IDirect3DDevice9, *const D3DVIEWPORT9) -> HRESULT,
    _get_viewport: usize,
    pub(crate) SetMaterial:
        unsafe extern "system" fn(*mut IDirect3DDevice9, *const D3DMATERIAL9) -> HRESULT,
    _get_material: usize,
    pub(crate) SetLight:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, *const D3DLIGHT9) -> HRESULT,
    _get_light: usize,
    pub(crate) LightEnable: unsafe extern "system" fn(*mut IDirect3DDevice9, u32, i32) -> HRESULT,
    _get_light_enable_to_clip_planes: [usize; 3],
    pub(crate) SetRenderState:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, u32) -> HRESULT,
    _get_render_state_to_get_texture: [usize; 7],
    pub(crate) SetTexture:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, *mut IDirect3DTexture9) -> HRESULT,
    _get_texture_stage_state: usize,
    pub(crate) SetTextureStageState:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, u32, u32) -> HRESULT,
    _get_sampler_state: usize,
    pub(crate) SetSamplerState:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, u32, u32) -> HRESULT,
    _validate_to_draw_indexed: [usize; 13],
    pub(crate) DrawPrimitiveUP:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, u32, *const c_void, u32) -> HRESULT,
    pub(crate) DrawIndexedPrimitiveUP: unsafe extern "system" fn(
        *mut IDirect3DDevice9,
        u32,
        u32,
        u32,
        u32,
        *const c_void,
        u32,
        *const c_void,
        u32,
    ) -> HRESULT,
    _process_vertices_to_declarations: [usize; 4],
    pub(crate) SetFVF: unsafe extern "system" fn(*mut IDirect3DDevice9, u32) -> HRESULT,
}

#[link(name = "d3d9")]
unsafe extern "system" {
    pub(crate) fn Direct3DCreate9(sdk_version: u32) -> *mut IDirect3D9;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(crate) fn GetClientRect(window: HWND, rect: *mut RECT) -> i32;
}
