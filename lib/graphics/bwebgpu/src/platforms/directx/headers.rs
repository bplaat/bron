/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Minimal shared Direct3D and DXGI ABI. Only declarations used by bwebgpu are included.
#![allow(missing_docs, reason = "Raw shared Direct3D and DXGI declarations")]
#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::upper_case_acronyms)]
#![allow(unused)]

use std::ffi::c_void;

pub(super) type BOOL = i32;
pub(super) type HANDLE = *mut c_void;
pub(super) type HWND = HANDLE;
pub(super) type HRESULT = i32;

#[repr(C)]
#[derive(PartialEq, Eq)]
pub(super) struct GUID {
    pub(super) data1: u32,
    pub(super) data2: u16,
    pub(super) data3: u16,
    pub(super) data4: [u8; 8],
}

#[repr(C)]
#[derive(Default, Clone)]
pub(super) struct RECT {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}

#[repr(C)]
pub(super) struct IUnknownVtbl {
    pub(super) QueryInterface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    pub(super) AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
    pub(super) Release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IDXGIObjectVtbl {
    base: IUnknownVtbl,
    _unused_3_6: [*const c_void; 4],
}

#[repr(C)]
struct IDXGIDeviceSubObjectVtbl {
    base: IDXGIObjectVtbl,
    _unused_7_7: [*const c_void; 1],
}

#[repr(C)]
pub(super) struct IDXGIFactory {
    vtbl: *const IDXGIFactoryVtbl,
}

#[repr(C)]
struct IDXGIFactoryVtbl {
    base: IDXGIObjectVtbl,
    _unused_7_7: [*const c_void; 1],
    MakeWindowAssociation:
        unsafe extern "system" fn(*mut IDXGIFactory, HWND, DXGI_MWA_FLAGS) -> i32,
    unused_9: *const c_void,
    CreateSwapChain: unsafe extern "system" fn(
        *mut IDXGIFactory,
        *mut c_void,
        *const DXGI_SWAP_CHAIN_DESC,
        *mut *mut c_void,
    ) -> i32,
    unused_11: *const c_void,
}

#[repr(C)]
struct IDXGIFactory1 {
    vtbl: *const IDXGIFactory1Vtbl,
}

#[repr(C)]
struct IDXGIFactory1Vtbl {
    base: IDXGIFactoryVtbl,
    EnumAdapters1: unsafe extern "system" fn(*mut IDXGIFactory1, u32, *mut *mut c_void) -> HRESULT,
    _unused_13_13: [*const c_void; 1],
}

#[repr(C)]
struct IDXGIFactory2 {
    vtbl: *const IDXGIFactory2Vtbl,
}

#[repr(C)]
struct IDXGIFactory2Vtbl {
    base: IDXGIFactory1Vtbl,
    _unused_14_14: [*const c_void; 1],
    CreateSwapChainForHwnd: unsafe extern "system" fn(
        *mut IDXGIFactory2,
        *mut c_void,
        HWND,
        *const DXGI_SWAP_CHAIN_DESC1,
        *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
        *mut c_void,
        *mut *mut c_void,
    ) -> i32,
    _unused_16_24: [*const c_void; 9],
}

#[repr(C)]
struct IDXGIFactory3 {
    vtbl: *const IDXGIFactory3Vtbl,
}

#[repr(C)]
struct IDXGIFactory3Vtbl {
    base: IDXGIFactory2Vtbl,
    _unused_25_25: [*const c_void; 1],
}

#[repr(C)]
pub(super) struct IDXGIFactory4 {
    vtbl: *const IDXGIFactory4Vtbl,
}

#[repr(C)]
struct IDXGIFactory4Vtbl {
    base: IDXGIFactory3Vtbl,
    _unused_26_26: [*const c_void; 1],
    EnumWarpAdapter:
        unsafe extern "system" fn(*mut IDXGIFactory4, *const GUID, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
pub(super) struct IDXGISwapChain {
    vtbl: *const IDXGISwapChainVtbl,
}

#[repr(C)]
struct IDXGISwapChainVtbl {
    base: IDXGIDeviceSubObjectVtbl,
    Present: unsafe extern "system" fn(*mut IDXGISwapChain, u32, DXGI_PRESENT) -> i32,
    GetBuffer:
        unsafe extern "system" fn(*mut IDXGISwapChain, u32, *const GUID, *mut *mut c_void) -> i32,
    _unused_10_12: [*const c_void; 3],
    ResizeBuffers:
        unsafe extern "system" fn(*mut IDXGISwapChain, u32, u32, u32, DXGI_FORMAT, u32) -> i32,
    _unused_14_17: [*const c_void; 4],
}

#[repr(C)]
pub(super) struct IDXGISwapChain1 {
    vtbl: *const IDXGISwapChain1Vtbl,
}

#[repr(C)]
struct IDXGISwapChain1Vtbl {
    base: IDXGISwapChainVtbl,
    _unused_18_28: [*const c_void; 11],
}

#[repr(C)]
struct IDXGISwapChain2Vtbl {
    base: IDXGISwapChain1Vtbl,
    _unused_29_35: [*const c_void; 7],
}

#[repr(C)]
pub(super) struct IDXGISwapChain3 {
    vtbl: *const IDXGISwapChain3Vtbl,
}

#[repr(C)]
struct IDXGISwapChain3Vtbl {
    base: IDXGISwapChain2Vtbl,
    GetCurrentBackBufferIndex: unsafe extern "system" fn(*mut IDXGISwapChain3) -> u32,
}

#[repr(C)]
pub(super) struct IDXGIAdapter1 {
    vtbl: *const IDXGIAdapter1Vtbl,
}

#[repr(C)]
struct IDXGIAdapterVtbl {
    base: IDXGIObjectVtbl,
    _unused_7_9: [*const c_void; 3],
}

#[repr(C)]
struct IDXGIAdapter1Vtbl {
    base: IDXGIAdapterVtbl,
    GetDesc1: unsafe extern "system" fn(*mut IDXGIAdapter1, *mut DXGI_ADAPTER_DESC1) -> HRESULT,
}

#[repr(C)]
pub(super) struct IDXGIAdapter {
    vtbl: *const IDXGIAdapterVtbl,
}

pub(super) type PCSTR = *const u8;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct D3D_DEPTH_STENCIL_DESC {
    pub(super) DepthEnable: i32,
    pub(super) DepthWriteMask: D3D_DEPTH_WRITE_MASK,
    pub(super) DepthFunc: D3D_COMPARISON_FUNC,
    pub(super) StencilEnable: i32,
    pub(super) StencilReadMask: u8,
    pub(super) StencilWriteMask: u8,
    pub(super) FrontFace: D3D_DEPTH_STENCILOP_DESC,
    pub(super) BackFace: D3D_DEPTH_STENCILOP_DESC,
}
pub(super) type D3D_DEPTH_WRITE_MASK = i32;
pub(super) type D3D_COMPARISON_FUNC = i32;
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct D3D_DEPTH_STENCILOP_DESC {
    pub(super) StencilFailOp: D3D_STENCIL_OP,
    pub(super) StencilDepthFailOp: D3D_STENCIL_OP,
    pub(super) StencilPassOp: D3D_STENCIL_OP,
    pub(super) StencilFunc: D3D_COMPARISON_FUNC,
}
pub(super) type D3D_STENCIL_OP = i32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct D3D_INPUT_ELEMENT_DESC {
    pub(super) SemanticName: PCSTR,
    pub(super) SemanticIndex: u32,
    pub(super) Format: DXGI_FORMAT,
    pub(super) InputSlot: u32,
    pub(super) AlignedByteOffset: u32,
    pub(super) InputSlotClass: D3D_INPUT_CLASSIFICATION,
    pub(super) InstanceDataStepRate: u32,
}
pub(super) type DXGI_FORMAT = i32;
pub(super) type D3D_INPUT_CLASSIFICATION = i32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct DXGI_SAMPLE_DESC {
    pub(super) Count: u32,
    pub(super) Quality: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct D3D_SAMPLER_DESC {
    pub(super) Filter: D3D_FILTER,
    pub(super) AddressU: D3D_TEXTURE_ADDRESS_MODE,
    pub(super) AddressV: D3D_TEXTURE_ADDRESS_MODE,
    pub(super) AddressW: D3D_TEXTURE_ADDRESS_MODE,
    pub(super) MipLODBias: f32,
    pub(super) MaxAnisotropy: u32,
    pub(super) ComparisonFunc: D3D_COMPARISON_FUNC,
    pub(super) BorderColor: [f32; 4],
    pub(super) MinLOD: f32,
    pub(super) MaxLOD: f32,
}
pub(super) type D3D_FILTER = i32;
pub(super) type D3D_TEXTURE_ADDRESS_MODE = i32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct DXGI_SWAP_CHAIN_DESC1 {
    pub(super) Width: u32,
    pub(super) Height: u32,
    pub(super) Format: DXGI_FORMAT,
    pub(super) Stereo: i32,
    pub(super) SampleDesc: DXGI_SAMPLE_DESC,
    pub(super) BufferUsage: u32,
    pub(super) BufferCount: u32,
    pub(super) Scaling: DXGI_SCALING,
    pub(super) SwapEffect: DXGI_SWAP_EFFECT,
    pub(super) AlphaMode: DXGI_ALPHA_MODE,
    pub(super) Flags: u32,
}
pub(super) type DXGI_SCALING = i32;
pub(super) type DXGI_SWAP_EFFECT = i32;
pub(super) type DXGI_ALPHA_MODE = i32;
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct DXGI_SWAP_CHAIN_FULLSCREEN_DESC {
    pub(super) RefreshRate: DXGI_RATIONAL,
    pub(super) ScanlineOrdering: DXGI_MODE_SCANLINE_ORDER,
    pub(super) Scaling: DXGI_MODE_SCALING,
    pub(super) Windowed: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct DXGI_RATIONAL {
    pub(super) Numerator: u32,
    pub(super) Denominator: u32,
}
pub(super) type DXGI_MODE_SCANLINE_ORDER = i32;
pub(super) type DXGI_MODE_SCALING = i32;
pub(super) type DXGI_MWA_FLAGS = i32;
pub(super) type DXGI_PRESENT = i32;

pub(super) const IDXGIFactory4: GUID = GUID {
    data1: 466020866,
    data2: 61238,
    data3: 17999,
    data4: [191, 12, 33, 202, 57, 229, 22, 138],
};
pub(super) const IDXGISwapChain3: GUID = GUID {
    data1: 2497289179,
    data2: 61944,
    data3: 19120,
    data4: [178, 54, 125, 160, 23, 14, 218, 177],
};

pub(super) unsafe fn Factory4_CreateSwapChainForHwnd(
    a0: *mut IDXGIFactory4,
    a1: *mut c_void,
    a2: HWND,
    a3: *const DXGI_SWAP_CHAIN_DESC1,
    a4: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    a5: *mut c_void,
    a6: *mut *mut c_void,
) -> i32 {
    unsafe { ((*(*a0).vtbl).base.base.CreateSwapChainForHwnd)(a0.cast(), a1, a2, a3, a4, a5, a6) }
}

pub(super) unsafe fn Factory4_MakeWindowAssociation(
    a0: *mut IDXGIFactory4,
    a1: HWND,
    a2: DXGI_MWA_FLAGS,
) -> i32 {
    unsafe { ((*(*a0).vtbl).base.base.base.base.MakeWindowAssociation)(a0.cast(), a1, a2) }
}
pub(super) unsafe fn SwapChain_GetBuffer(
    a0: *mut IDXGISwapChain,
    a1: u32,
    a2: *const GUID,
    a3: *mut *mut c_void,
) -> i32 {
    unsafe { ((*(*a0).vtbl).GetBuffer)(a0.cast(), a1, a2, a3) }
}
pub(super) unsafe fn SwapChain_ResizeBuffers(
    a0: *mut IDXGISwapChain,
    a1: u32,
    a2: u32,
    a3: u32,
    a4: DXGI_FORMAT,
    a5: u32,
) -> i32 {
    unsafe { ((*(*a0).vtbl).ResizeBuffers)(a0.cast(), a1, a2, a3, a4, a5) }
}
pub(super) unsafe fn SwapChain_Present(a0: *mut IDXGISwapChain, a1: u32, a2: DXGI_PRESENT) -> i32 {
    unsafe { ((*(*a0).vtbl).Present)(a0.cast(), a1, a2) }
}

pub(super) unsafe fn SwapChain3_GetCurrentBackBufferIndex(a0: *mut IDXGISwapChain3) -> u32 {
    unsafe { ((*(*a0).vtbl).GetCurrentBackBufferIndex)(a0) }
}

#[repr(C)]
pub(super) struct DXGI_ADAPTER_DESC1 {
    pub(super) Description: [u16; 128],
    pub(super) VendorId: u32,
    pub(super) DeviceId: u32,
    pub(super) SubSysId: u32,
    pub(super) Revision: u32,
    pub(super) DedicatedVideoMemory: usize,
    pub(super) DedicatedSystemMemory: usize,
    pub(super) SharedSystemMemory: usize,
    pub(super) AdapterLuid: [u32; 2],
    pub(super) Flags: u32,
}

pub(super) unsafe fn Factory_EnumAdapters1(
    factory: *mut IDXGIFactory4,
    index: u32,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { ((*(*factory).vtbl).base.base.base.EnumAdapters1)(factory.cast(), index, out) }
}

pub(super) unsafe fn Adapter_GetDesc1(
    adapter: *mut IDXGIAdapter1,
    desc: *mut DXGI_ADAPTER_DESC1,
) -> HRESULT {
    unsafe { ((*(*adapter).vtbl).GetDesc1)(adapter, desc) }
}

// IDXGIFactory4::EnumWarpAdapter, following EnumAdapterByLuid.
pub(super) unsafe fn Factory4_EnumWarpAdapter(
    factory: *mut IDXGIFactory4,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { ((*(*factory).vtbl).EnumWarpAdapter)(factory, iid, out) }
}
pub(super) const IDXGIAdapter: GUID = GUID {
    data1: 0x2411e7e1,
    data2: 0x12ac,
    data3: 0x4ccf,
    data4: [0xbd, 0x14, 0x97, 0x98, 0xe8, 0x53, 0x4d, 0xc0],
};

#[cfg(feature = "window")]
#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn GetClientRect(window: HWND, rect: *mut RECT) -> BOOL;
}

#[repr(C)]
pub(super) struct DXGI_SWAP_CHAIN_DESC {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) refresh: [u32; 2],
    pub(super) format: i32,
    pub(super) scanline: u32,
    pub(super) scaling: u32,
    pub(super) sample: DXGI_SAMPLE_DESC,
    pub(super) usage: u32,
    pub(super) count: u32,
    pub(super) window: HWND,
    pub(super) windowed: i32,
    pub(super) effect: u32,
    pub(super) flags: u32,
}
#[cfg(feature = "window")]
#[link(name = "dxgi")]
unsafe extern "system" {
    pub(super) fn CreateDXGIFactory1(iid: &GUID, out: *mut *mut c_void) -> i32;
}
pub(super) unsafe fn Factory_CreateSwapChain(
    factory: *mut IDXGIFactory,
    device: *mut c_void,
    desc: &DXGI_SWAP_CHAIN_DESC,
    out: *mut *mut c_void,
) -> i32 {
    unsafe { ((*(*factory).vtbl).CreateSwapChain)(factory, device, desc, out) }
}
