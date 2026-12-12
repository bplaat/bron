/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Direct3D 11 and DXGI 1.1 ABI. Unused COM slots retain their SDK order.
#![allow(non_snake_case)]
use super::*;
pub(super) type Raw = *mut c_void;
pub(super) type Out = *mut Raw;
type Slot = *const c_void;
type Create = unsafe extern "system" fn(Raw, Slot, Out) -> i32;
type View = unsafe extern "system" fn(Raw, Raw, Slot, Out) -> i32;
type Shader = unsafe extern "system" fn(Raw, Slot, usize, Raw, Out) -> i32;
type Bind = unsafe extern "system" fn(Raw, u32, u32, *const Raw);
type SetShader = unsafe extern "system" fn(Raw, Raw, *const Raw, u32);

#[repr(C)]
pub(super) struct DeviceTable {
    unused_0_2: [Slot; 3],
    pub CreateBuffer: unsafe extern "system" fn(Raw, &BufferDesc, Slot, Out) -> i32,
    texture1d: Slot,
    pub CreateTexture2D: unsafe extern "system" fn(Raw, &TextureDesc, Slot, Out) -> i32,
    texture3d: Slot,
    pub CreateShaderResourceView: View,
    uav: Slot,
    pub CreateRenderTargetView: View,
    pub CreateDepthStencilView: View,
    pub CreateInputLayout:
        unsafe extern "system" fn(Raw, *const D3D_INPUT_ELEMENT_DESC, u32, Slot, usize, Out) -> i32,
    pub CreateVertexShader: Shader,
    geometry: [Slot; 2],
    pub CreatePixelShader: Shader,
    unused_16_19: [Slot; 4],
    pub CreateBlendState: Create,
    pub CreateDepthStencilState: Create,
    pub CreateRasterizerState: Create,
    pub CreateSamplerState: Create,
}

#[repr(C)]
pub(super) struct ImmediateTable {
    unused_0_6: [Slot; 7],
    pub VSSetConstantBuffers: Bind,
    pub PSSetShaderResources: Bind,
    pub PSSetShader: SetShader,
    pub PSSetSamplers: Bind,
    pub VSSetShader: SetShader,
    unused_12_13: [Slot; 2],
    #[cfg(feature = "image")]
    pub Map: unsafe extern "system" fn(Raw, Raw, u32, u32, u32, &mut Mapped) -> i32,
    #[cfg(feature = "image")]
    pub Unmap: unsafe extern "system" fn(Raw, Raw, u32),
    #[cfg(not(feature = "image"))]
    map: [Slot; 2],
    pub PSSetConstantBuffers: Bind,
    pub IASetInputLayout: unsafe extern "system" fn(Raw, Raw),
    pub IASetVertexBuffers:
        unsafe extern "system" fn(Raw, u32, u32, *const Raw, *const u32, *const u32),
    pub IASetIndexBuffer: unsafe extern "system" fn(Raw, Raw, i32, u32),
    pub DrawIndexedInstanced: unsafe extern "system" fn(Raw, u32, u32, u32, i32, u32),
    pub DrawInstanced: unsafe extern "system" fn(Raw, u32, u32, u32, u32),
    unused_22_23: [Slot; 2],
    pub IASetPrimitiveTopology: unsafe extern "system" fn(Raw, u32),
    pub VSSetShaderResources: Bind,
    unused_26_32: [Slot; 7],
    pub OMSetRenderTargets: unsafe extern "system" fn(Raw, u32, *const Raw, Raw),
    unused_34: Slot,
    pub OMSetBlendState: unsafe extern "system" fn(Raw, Raw, *const f32, u32),
    pub OMSetDepthStencilState: unsafe extern "system" fn(Raw, Raw, u32),
    unused_37_42: [Slot; 6],
    pub RSSetState: unsafe extern "system" fn(Raw, Raw),
    pub RSSetViewports: unsafe extern "system" fn(Raw, u32, *const f32),
    pub RSSetScissorRects: unsafe extern "system" fn(Raw, u32, *const i32),
    unused_46: Slot,
    pub CopyResource: unsafe extern "system" fn(Raw, Raw, Raw),
    pub UpdateSubresource: unsafe extern "system" fn(Raw, Raw, u32, *const u32, Slot, u32, u32),
    unused_49: Slot,
    pub ClearRenderTargetView: unsafe extern "system" fn(Raw, Raw, *const f32),
    unused_51_52: [Slot; 2],
    pub ClearDepthStencilView: unsafe extern "system" fn(Raw, Raw, u32, f32, u8),
}

#[repr(C)]
pub(super) struct BufferDesc {
    pub size: u32,
    pub usage: u32,
    pub bind: u32,
    pub cpu: u32,
    pub misc: u32,
    pub stride: u32,
}
#[repr(C)]
pub(super) struct TextureDesc {
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub layers: u32,
    pub format: i32,
    pub sample: DXGI_SAMPLE_DESC,
    pub usage: u32,
    pub bind: u32,
    pub cpu: u32,
    pub misc: u32,
}
#[repr(C)]
pub(super) struct BlendDesc {
    pub alpha_coverage: i32,
    pub independent: i32,
    pub targets: [BlendTarget; 8],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct BlendTarget {
    pub enable: i32,
    pub src: i32,
    pub dst: i32,
    pub op: i32,
    pub src_alpha: i32,
    pub dst_alpha: i32,
    pub op_alpha: i32,
    pub mask: u8,
}
#[repr(C)]
pub(super) struct RasterDesc {
    pub fill: i32,
    pub cull: i32,
    pub ccw: i32,
    pub bias: i32,
    pub clamp: f32,
    pub slope: f32,
    pub clip: i32,
    pub scissor: i32,
    pub msaa: i32,
    pub line: i32,
}
#[cfg(feature = "image")]
#[repr(C)]
#[derive(Default)]
pub(super) struct Mapped {
    pub data: *const u8,
    pub pitch: u32,
    pub depth_pitch: u32,
}

#[link(name = "d3d11")]
unsafe extern "system" {
    pub(super) fn D3D11CreateDevice(
        adapter: Raw,
        driver: u32,
        software: Raw,
        flags: u32,
        levels: *const u32,
        count: u32,
        sdk: u32,
        device: Out,
        level: *mut u32,
        context: Out,
    ) -> i32;
}
