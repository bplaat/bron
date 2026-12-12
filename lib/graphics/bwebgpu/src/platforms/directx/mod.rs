/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Shared DXGI formats and COM ownership for Direct3D 11 and 12.
use std::ffi::c_void;
use std::ptr::{self, NonNull};

use headers::*;

use crate::*;

#[cfg(any(feature = "fallback", target_vendor = "win7"))]
pub(super) mod d3d11;
#[cfg(not(target_vendor = "win7"))]
pub(super) mod d3d12;
mod headers;

fn check(result: i32) -> Result<()> {
    if result >= 0 {
        Ok(())
    } else {
        Err(Error(format!("Direct3D error 0x{:08x}", result as u32)))
    }
}

/// One owned COM reference.
struct ComPtr<T>(NonNull<T>);

impl<T> ComPtr<T> {
    /// The out parameter must receive an owned reference to T.
    unsafe fn create(create: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<Self> {
        let mut value = ptr::null_mut();
        let result = create(&mut value);
        let owned = unsafe { Self::from_raw(value.cast()) };
        check(result)?;
        owned.ok_or_else(|| Error("COM returned null".into()))
    }

    /// Takes over an owned reference to a live COM interface.
    unsafe fn from_raw(pointer: *mut T) -> Option<Self> {
        NonNull::new(pointer).map(Self)
    }

    const fn as_ptr(&self) -> *mut T {
        self.0.as_ptr()
    }

    const fn as_raw(&self) -> *mut c_void {
        self.as_ptr().cast()
    }

    fn unknown(&self) -> &IUnknownVtbl {
        unsafe { &**self.as_ptr().cast::<*const IUnknownVtbl>() }
    }
}

impl<T> Clone for ComPtr<T> {
    fn clone(&self) -> Self {
        unsafe { (self.unknown().AddRef)(self.as_raw()) };
        Self(self.0)
    }
}

impl<T> Drop for ComPtr<T> {
    fn drop(&mut self) {
        unsafe { (self.unknown().Release)(self.as_raw()) };
    }
}

const fn format(value: TextureFormat) -> i32 {
    match value {
        TextureFormat::Rgba8Unorm => 28,
        TextureFormat::Rgba8UnormSrgb => 29,
        TextureFormat::Bgra8Unorm => 87,
        TextureFormat::Bgra8UnormSrgb => 91,
        TextureFormat::Depth32Float => 40,
    }
}

const fn blend_factor(value: BlendFactor) -> i32 {
    match value {
        BlendFactor::Zero => 1,
        BlendFactor::One => 2,
        BlendFactor::Src => 3,
        BlendFactor::OneMinusSrc => 4,
        BlendFactor::SrcAlpha => 5,
        BlendFactor::OneMinusSrcAlpha => 6,
        BlendFactor::Dst => 9,
        BlendFactor::OneMinusDst => 10,
        BlendFactor::DstAlpha => 7,
        BlendFactor::OneMinusDstAlpha => 8,
        BlendFactor::SrcAlphaSaturated => 11,
    }
}

fn sampler_desc(desc: &SamplerDescriptor<'_>) -> D3D_SAMPLER_DESC {
    D3D_SAMPLER_DESC {
        Filter: (if desc.min_filter == FilterMode::Linear {
            16
        } else {
            0
        }) | (if desc.mag_filter == FilterMode::Linear {
            4
        } else {
            0
        }) | i32::from(desc.mipmap_filter == FilterMode::Linear),
        AddressU: if desc.address_mode_u == AddressMode::Repeat {
            1
        } else {
            3
        },
        AddressV: if desc.address_mode_v == AddressMode::Repeat {
            1
        } else {
            3
        },
        AddressW: if desc.address_mode_w == AddressMode::Repeat {
            1
        } else {
            3
        },
        MaxAnisotropy: 1,
        ComparisonFunc: 8,
        MinLOD: desc.lod_min_clamp,
        MaxLOD: desc.lod_max_clamp,
        ..Default::default()
    }
}
fn input_layout(desc: &RenderPipelineDescriptor<'_>) -> Vec<D3D_INPUT_ELEMENT_DESC> {
    let layout = desc.vertex.buffers.first().and_then(Option::as_ref);
    layout
        .into_iter()
        .flat_map(|layout| layout.attributes)
        .map(|attribute| D3D_INPUT_ELEMENT_DESC {
            SemanticName: c"LOC".as_ptr().cast(),
            SemanticIndex: attribute.shader_location,
            Format: match attribute.format {
                VertexFormat::Float32x2 => 16,
                VertexFormat::Float32x3 => 6,
                VertexFormat::Uint32x2 => 17,
                VertexFormat::Uint32x3 => 7,
                VertexFormat::Float32x4 => 2,
                VertexFormat::Uint8x4 => 30,
                VertexFormat::Unorm8x4 => 28,
                VertexFormat::Sint16x4 => 14,
            },
            AlignedByteOffset: attribute.offset as u32,
            InputSlotClass: i32::from(
                layout.is_some_and(|layout| layout.step_mode == VertexStepMode::Instance),
            ),
            InstanceDataStepRate: u32::from(
                layout.is_some_and(|layout| layout.step_mode == VertexStepMode::Instance),
            ),
            ..Default::default()
        })
        .collect()
}

fn depth_stencil_desc(depth: Option<DepthStencilState>) -> D3D_DEPTH_STENCIL_DESC {
    let stencil = D3D_DEPTH_STENCILOP_DESC {
        StencilFailOp: 1,
        StencilDepthFailOp: 1,
        StencilPassOp: 1,
        StencilFunc: 8,
    };
    D3D_DEPTH_STENCIL_DESC {
        DepthEnable: i32::from(depth.is_some()),
        DepthWriteMask: i32::from(depth.is_some_and(|s| s.depth_write_enabled.unwrap_or(false))),
        DepthFunc: depth
            .and_then(|s| s.depth_compare)
            .unwrap_or(CompareFunction::LessEqual) as i32,
        FrontFace: stencil,
        BackFace: stencil,
        ..Default::default()
    }
}

#[cfg(feature = "window")]
const SURFACE_FORMATS: [TextureFormat; 2] =
    [TextureFormat::Bgra8UnormSrgb, TextureFormat::Bgra8Unorm];

#[cfg(feature = "window")]
fn window_handle(attachment: &bwindow::WindowAttachment, backend: &str) -> Result<HWND> {
    match unsafe { attachment.content_handle() } {
        Some(bwindow::NativeContentHandle::Win32(window)) => Ok(window),
        _ => Err(Error(format!("{backend} requires a Win32 window"))),
    }
}

#[cfg(feature = "window")]
fn window_size(window: HWND) -> (u32, u32) {
    let mut rect = RECT::default();
    if unsafe { GetClientRect(window, &mut rect) } == 0 {
        return (0, 0);
    }
    (
        (rect.right - rect.left).max(0) as u32,
        (rect.bottom - rect.top).max(0) as u32,
    )
}
