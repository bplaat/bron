/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The declarations of `d3d9.h` and `winuser.h` the renderer uses. The interfaces list the
//! methods it calls at their place in the table, the others as padding.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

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
pub(crate) const D3DFMT_D24X8: u32 = 77;
pub(crate) const D3DFMT_D16: u32 = 80;
pub(crate) const D3DSWAPEFFECT_DISCARD: u32 = 1;
pub(crate) const D3DPRESENT_INTERVAL_IMMEDIATE: u32 = 0x8000_0000;
pub(crate) const D3DCLEAR_TARGET: u32 = 0x1;
pub(crate) const D3DCLEAR_ZBUFFER: u32 = 0x2;
pub(crate) const D3DFVF_XYZ: u32 = 0x2;
pub(crate) const D3DFVF_DIFFUSE: u32 = 0x40;
pub(crate) const D3DPT_TRIANGLELIST: u32 = 4;
pub(crate) const D3DERR_DEVICENOTRESET: HRESULT = 0x8876_0869_u32 as HRESULT;

// D3DRENDERSTATETYPE and its values
pub(crate) const D3DRS_ZENABLE: u32 = 7;
pub(crate) const D3DRS_ZWRITEENABLE: u32 = 14;
pub(crate) const D3DRS_SRCBLEND: u32 = 19;
pub(crate) const D3DRS_DESTBLEND: u32 = 20;
pub(crate) const D3DRS_CULLMODE: u32 = 22;
pub(crate) const D3DRS_ZFUNC: u32 = 23;
pub(crate) const D3DRS_ALPHABLENDENABLE: u32 = 27;
pub(crate) const D3DRS_LIGHTING: u32 = 137;
pub(crate) const D3DCULL_NONE: u32 = 1;
pub(crate) const D3DCMP_LESSEQUAL: u32 = 4;
pub(crate) const D3DBLEND_SRCALPHA: u32 = 5;
pub(crate) const D3DBLEND_INVSRCALPHA: u32 = 6;

// D3DTEXTURESTAGESTATETYPE and its values
pub(crate) const D3DTSS_COLOROP: u32 = 1;
pub(crate) const D3DTSS_COLORARG1: u32 = 2;
pub(crate) const D3DTSS_ALPHAOP: u32 = 4;
pub(crate) const D3DTSS_ALPHAARG1: u32 = 5;
pub(crate) const D3DTOP_SELECTARG1: u32 = 2;
pub(crate) const D3DTA_DIFFUSE: u32 = 0;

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
    _back_buffer_to_depth_stencil: [usize; 23],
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
    _transforms_to_clip_planes: [usize; 13],
    pub(crate) SetRenderState:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, u32) -> HRESULT,
    _state_blocks_to_texture_stages: [usize; 9],
    pub(crate) SetTextureStageState:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, u32, u32) -> HRESULT,
    _samplers_to_draw_indexed: [usize; 15],
    pub(crate) DrawPrimitiveUP:
        unsafe extern "system" fn(*mut IDirect3DDevice9, u32, u32, *const c_void, u32) -> HRESULT,
    _draw_indexed_up_to_declarations: [usize; 5],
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
