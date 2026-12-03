/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Direct3D DDI at DirectX 8.1 level for the fixed function pipeline, with hardware transform
//! and lighting and without vertex and pixel shaders. Microsoft's runtimes turn every Direct3D
//! interface into DrawPrimitives2 command buffers, DirectX 7's for Direct3D 3 to 7 and DirectX 8's
//! for Direct3D 8, which the page reads straight from the calling process and renders with WebGPU;
//! the driver forwards their addresses and the surfaces they use by their CreateSurfaceEx handles.
//! Before the CPU reads or writes a surface the GPU may have rendered, the driver waits on a fence
//! until the page synced the VRAM.

use core::arch::asm;
use core::ptr;

use v86::ddi::*;
use v86::gpu::*;
use v86::port;

use crate::{Pdev, gdi, pdev};

const TRUE: Bool = 1;
/// Fence polls before the driver halts between polls
const FENCE_SPINS: u32 = 1000;
/// How long DirectDraw waits for a fence before it hears the GPU is still drawing, in milliseconds
const FENCE_TIMEOUT_MS: i64 = 1000;
/// The interrupt flag of EFLAGS
const EFLAGS_IF: u32 = 0x200;
const MAX_SURFACES: usize = 96;
const TEXTURE_FORMATS: usize = 15;
const Z_FORMATS: usize = 3;
const BUFFER_WORDS: usize = D3D_SURFACE_HEADER_WORDS + D3D_MAX_LEVELS * D3D_LEVEL_WORDS;

/// The commands of Direct3D's callbacks, some of which have no PDEV. Every DirectDraw, Direct3D and
/// GDI call of the driver holds the display's device lock, so one call uses it at a time, and the
/// image has no pagefile, so the page always finds the words.
static mut BUFFER: [u32; BUFFER_WORDS] = [0; BUFFER_WORDS];
static mut NEXT_CONTEXT: u32 = 0;

/// The answer to `GUID_ZPixelFormats`: a count, then the formats
#[repr(C)]
struct ZFormats {
    count: u32,
    formats: [DdPixelFormat; Z_FORMATS],
}

/// What Direct3D finds through the HAL info, kept in the PDEV for as long as it lives
pub(crate) struct D3d {
    global: D3dNtHalGlobalDriverData,
    callbacks: D3dNtHalCallbacks,
    formats: [DdSurfaceDesc; TEXTURE_FORMATS],
    /// The page has Direct3D surfaces in the VRAM, so blits and locks sync with the GPU first
    pub(crate) used: bool,
    pub(crate) presented: bool,
}

const fn four_cc(code: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*code)
}

const fn rgb(flags: u32, bits: u32, red: u32, green: u32, blue: u32, alpha: u32) -> DdPixelFormat {
    DdPixelFormat {
        dw_size: size_of::<DdPixelFormat>() as u32,
        dw_flags: flags,
        dw_four_cc: 0,
        dw_rgb_bit_count: bits,
        dw_r_bit_mask: red,
        dw_g_bit_mask: green,
        dw_b_bit_mask: blue,
        dw_rgb_alpha_bit_mask: alpha,
    }
}

/// The compressed texture formats: their FourCC codes and the page's formats
const DXT: [(u32, u32); 5] = [
    (four_cc(b"DXT1"), GPU_FORMAT_DXT1),
    (four_cc(b"DXT2"), GPU_FORMAT_DXT2),
    (four_cc(b"DXT3"), GPU_FORMAT_DXT3),
    (four_cc(b"DXT4"), GPU_FORMAT_DXT4),
    (four_cc(b"DXT5"), GPU_FORMAT_DXT5),
];

/// The FourCC codes DirectDraw checks the texture formats against
pub(crate) const FOUR_CC_CODES: [u32; 5] = [DXT[0].0, DXT[1].0, DXT[2].0, DXT[3].0, DXT[4].0];

const fn four_cc_format(code: u32) -> DdPixelFormat {
    let mut format = rgb(DDPF_FOURCC, 0, 0, 0, 0, 0);
    format.dw_four_cc = code;
    format
}

/// The texture formats Direct3D enumerates
const TEXTURE_PIXEL_FORMATS: [DdPixelFormat; TEXTURE_FORMATS] = [
    rgb(DDPF_RGB, 16, 0xF800, 0x07E0, 0x001F, 0),
    rgb(DDPF_RGB, 16, 0x7C00, 0x03E0, 0x001F, 0),
    rgb(
        DDPF_RGB | DDPF_ALPHAPIXELS,
        16,
        0x7C00,
        0x03E0,
        0x001F,
        0x8000,
    ),
    rgb(
        DDPF_RGB | DDPF_ALPHAPIXELS,
        16,
        0x0F00,
        0x00F0,
        0x000F,
        0xF000,
    ),
    rgb(DDPF_RGB, 32, 0xFF_0000, 0xFF00, 0xFF, 0),
    rgb(
        DDPF_RGB | DDPF_ALPHAPIXELS,
        32,
        0xFF_0000,
        0xFF00,
        0xFF,
        0xFF00_0000,
    ),
    rgb(DDPF_RGB | DDPF_PALETTEINDEXED8, 8, 0, 0, 0, 0),
    rgb(DDPF_LUMINANCE, 8, 0xFF, 0, 0, 0),
    rgb(DDPF_LUMINANCE | DDPF_ALPHAPIXELS, 16, 0xFF, 0, 0, 0xFF00),
    rgb(DDPF_BUMPDUDV, 16, 0xFF, 0xFF00, 0, 0),
    four_cc_format(DXT[0].0),
    four_cc_format(DXT[1].0),
    four_cc_format(DXT[2].0),
    four_cc_format(DXT[3].0),
    four_cc_format(DXT[4].0),
];

/// The Z buffer formats: depth bits, stencil bits, depth mask and stencil mask in the RGB fields
const Z_PIXEL_FORMATS: [DdPixelFormat; Z_FORMATS] = [
    rgb(DDPF_ZBUFFER, 16, 0, 0xFFFF, 0, 0),
    rgb(DDPF_ZBUFFER, 32, 0, 0xFFFF_FF00, 0, 0),
    rgb(
        DDPF_ZBUFFER | DDPF_STENCILBUFFER,
        32,
        8,
        0xFFFF_FF00,
        0xFF,
        0,
    ),
];

/// The D3DFORMATs of DirectX 8's format list with their D3DFORMAT_OP operations and the page's
/// formats: textures, cube maps, render targets, display modes, Z buffers
const D3D_FORMATS: [(u32, u32, u32); 19] = {
    const TEXTURE: u32 = D3DFORMAT_OP_TEXTURE | D3DFORMAT_OP_CUBETEXTURE;
    const TARGET: u32 = D3DFORMAT_OP_OFFSCREEN_RENDERTARGET | D3DFORMAT_OP_OFFSCREENPLAIN;
    const DISPLAY: u32 = D3DFORMAT_OP_SAME_FORMAT_RENDERTARGET
        | D3DFORMAT_OP_DISPLAYMODE
        | D3DFORMAT_OP_3DACCELERATION;
    const DEPTH: u32 = D3DFORMAT_OP_ZSTENCIL | D3DFORMAT_OP_ZSTENCIL_WITH_ARBITRARY_COLOR_DEPTH;
    [
        (22, TEXTURE | TARGET | DISPLAY, GPU_FORMAT_XRGB8888),
        (
            21,
            TEXTURE | TARGET | D3DFORMAT_OP_SAME_FORMAT_UP_TO_ALPHA_RENDERTARGET,
            GPU_FORMAT_ARGB8888,
        ),
        (23, TEXTURE | TARGET | DISPLAY, GPU_FORMAT_RGB565),
        (24, TEXTURE | TARGET, GPU_FORMAT_XRGB1555),
        (25, TEXTURE | TARGET, GPU_FORMAT_ARGB1555),
        (26, TEXTURE | TARGET, GPU_FORMAT_ARGB4444),
        (28, TEXTURE, GPU_FORMAT_A8),
        (
            41,
            D3DFORMAT_OP_TEXTURE | D3DFORMAT_OP_DISPLAYMODE,
            GPU_FORMAT_P8,
        ),
        (50, TEXTURE, GPU_FORMAT_L8),
        (51, TEXTURE, GPU_FORMAT_A8L8),
        (60, D3DFORMAT_OP_TEXTURE, GPU_FORMAT_V8U8),
        (80, DEPTH, GPU_FORMAT_Z16),
        (75, DEPTH, GPU_FORMAT_Z24S8),
        (77, DEPTH, GPU_FORMAT_Z24X8),
        (DXT[0].0, TEXTURE, DXT[0].1),
        (DXT[1].0, TEXTURE, DXT[1].1),
        (DXT[2].0, TEXTURE, DXT[2].1),
        (DXT[3].0, TEXTURE, DXT[3].1),
        (DXT[4].0, TEXTURE, DXT[4].1),
    ]
};

/// The page's format of a DirectDraw pixel format
pub(crate) fn format(pf: &DdPixelFormat) -> Option<u32> {
    let flags = pf.dw_flags;
    let alpha = flags & DDPF_ALPHAPIXELS != 0;
    // DirectX 8 names its formats by D3DFORMAT
    if flags & DDPF_D3DFORMAT != 0 {
        let code = pf.dw_four_cc;
        return D3D_FORMATS.iter().find(|f| f.0 == code).map(|f| f.2);
    }
    Some(if flags & DDPF_FOURCC != 0 {
        DXT.iter().find(|dxt| dxt.0 == pf.dw_four_cc)?.1
    } else if flags & DDPF_ZBUFFER != 0 {
        match (pf.dw_rgb_bit_count, flags & DDPF_STENCILBUFFER != 0) {
            (16, false) => GPU_FORMAT_Z16,
            (32, false) => GPU_FORMAT_Z24X8,
            (32, true) => GPU_FORMAT_Z24S8,
            _ => return None,
        }
    } else if flags & DDPF_BUMPDUDV != 0 {
        (pf.dw_rgb_bit_count == 16).then_some(GPU_FORMAT_V8U8)?
    } else if flags & DDPF_LUMINANCE != 0 {
        match (pf.dw_rgb_bit_count, alpha) {
            (8, false) => GPU_FORMAT_L8,
            (16, true) => GPU_FORMAT_A8L8,
            _ => return None,
        }
    } else if flags & DDPF_PALETTEINDEXED8 != 0 {
        GPU_FORMAT_P8
    } else if flags & DDPF_RGB == 0 {
        (flags & DDPF_ALPHA != 0 && pf.dw_rgb_bit_count == 8).then_some(GPU_FORMAT_A8)?
    } else {
        match (pf.dw_rgb_bit_count, pf.dw_r_bit_mask, alpha) {
            (16, 0xF800, _) => GPU_FORMAT_RGB565,
            (16, 0x7C00, false) => GPU_FORMAT_XRGB1555,
            (16, 0x7C00, true) => GPU_FORMAT_ARGB1555,
            (16, 0x0F00, true) => GPU_FORMAT_ARGB4444,
            (32, 0xFF_0000, false) => GPU_FORMAT_XRGB8888,
            (32, 0xFF_0000, true) => GPU_FORMAT_ARGB8888,
            _ => return None,
        }
    })
}

/// The primary's format, which surfaces without their own pixel format have
pub(crate) fn display_format(pdev: &Pdev) -> Option<u32> {
    match pdev.mode.bpp {
        16 => Some(GPU_FORMAT_RGB565),
        32 => Some(GPU_FORMAT_XRGB8888),
        _ => None,
    }
}

/// The format of a surface, Z buffers without a pixel format get the display's depth
///
/// # Safety
///
/// The surface is valid.
pub(crate) unsafe fn surface_format(pdev: &Pdev, local: &DdSurfaceLocal) -> Option<u32> {
    // SAFETY: Surfaces have their global part
    let global = unsafe { &*local.lp_gbl };
    if local.dw_flags & DDRAWISURF_HASPIXELFORMAT != 0 {
        format(&global.ddpf_surface)
    } else if local.dds_caps & DDSCAPS_ZBUFFER != 0 {
        Some(if pdev.mode.bpp == 16 {
            GPU_FORMAT_Z16
        } else {
            GPU_FORMAT_Z24X8
        })
    } else {
        display_format(pdev)
    }
}

/// The formats the page renders into, through its BGRA8 render targets
pub(crate) const fn renders(format: u32) -> bool {
    matches!(
        format,
        GPU_FORMAT_RGB565
            | GPU_FORMAT_XRGB1555
            | GPU_FORMAT_ARGB1555
            | GPU_FORMAT_ARGB4444
            | GPU_FORMAT_XRGB8888
            | GPU_FORMAT_ARGB8888
    )
}

/// The bytes a row of pixels of a format takes, 0 for DXT
pub(crate) const fn bytes_per_pixel(format: u32) -> u32 {
    match format {
        GPU_FORMAT_P8 | GPU_FORMAT_L8 | GPU_FORMAT_A8 => 1,
        GPU_FORMAT_XRGB8888 | GPU_FORMAT_ARGB8888 | GPU_FORMAT_Z24X8 | GPU_FORMAT_Z24S8 => 4,
        GPU_FORMAT_DXT1..=GPU_FORMAT_DXT5 => 0,
        _ => 2,
    }
}

/// The bytes of a DXT surface, its 4x4 blocks one after the other
pub(crate) const fn dxt_size(format: u32, width: u32, height: u32) -> u32 {
    let block = if format == GPU_FORMAT_DXT1 { 8 } else { 16 };
    width.div_ceil(4) * height.div_ceil(4) * block
}

fn prim_caps() -> D3dPrimCaps {
    D3dPrimCaps {
        dw_size: size_of::<D3dPrimCaps>() as u32,
        // MASKZ, CULLNONE, CULLCW, CULLCCW
        dw_misc_caps: 0x2 | 0x10 | 0x20 | 0x40,
        // ZTEST, SUBPIXEL, FOGVERTEX, FOGTABLE, MIPMAPLODBIAS, ZBIAS, FOGRANGE, ANISOTROPY,
        // WFOG, ZFOG
        dw_raster_caps: 0x10
            | 0x20
            | 0x80
            | 0x100
            | 0x2000
            | 0x4000
            | 0x1_0000
            | 0x2_0000
            | 0x10_0000
            | 0x20_0000,
        dw_z_cmp_caps: 0xFF,
        dw_src_blend_caps: 0x1FFF,
        dw_dest_blend_caps: 0x1FFF,
        dw_alpha_cmp_caps: 0xFF,
        // Flat and Gouraud color and specular in both color models, alpha and fog: Retained Mode runs
        // the HAL in its mono model
        dw_shade_caps: 0x1
            | 0x2
            | 0x4
            | 0x8
            | 0x40
            | 0x80
            | 0x100
            | 0x200
            | 0x1000
            | 0x4000
            | 0x4_0000
            | 0x8_0000,
        // PERSPECTIVE, POW2, ALPHA, TRANSPARENCY, TEXREPEATNOTSCALEDBYSIZE, ALPHAPALETTE, PROJECTED,
        // CUBEMAP
        dw_texture_caps: 0x1 | 0x2 | 0x4 | 0x8 | 0x40 | 0x80 | 0x400 | 0x800,
        // Point, linear and anisotropic, with and without mipmaps
        dw_texture_filter_caps: 0x3F | 0x700 | 0x3_0000 | 0x700_0000,
        // DECAL, MODULATE, DECALALPHA, MODULATEALPHA, COPY and ADD, not the mask blends
        dw_texture_blend_caps: 0x1 | 0x2 | 0x4 | 0x8 | 0x40 | 0x80,
        // WRAP, MIRROR, CLAMP, INDEPENDENTUV
        dw_texture_address_caps: 0x1 | 0x2 | 0x4 | 0x10,
        dw_stipple_width: 0,
        dw_stipple_height: 0,
    }
}

/// Fills the Direct3D parts of the HAL, in every mode: DirectDraw refuses a HAL whose Direct3D
/// parts go away with a mode change. Rendering needs a 16 or 32 bpp mode, the depths the caps list.
///
/// # Safety
///
/// The PDEV outlives Direct3D's use of the pointers.
pub(crate) unsafe fn fill_hal_info(pdev: &mut Pdev, info: &mut DdHalInfo) {
    let d3d = &mut pdev.d3d;
    for (desc, format) in d3d.formats.iter_mut().zip(TEXTURE_PIXEL_FORMATS) {
        // SAFETY: The description is plain data
        *desc = unsafe { core::mem::zeroed() };
        desc.dw_size = size_of::<DdSurfaceDesc>() as u32;
        desc.dw_flags = DDSD_CAPS | DDSD_PIXELFORMAT;
        desc.dds_caps = DDSCAPS_TEXTURE;
        desc.ddpf_pixel_format = format;
    }
    let caps = prim_caps();
    d3d.global = D3dNtHalGlobalDriverData {
        dw_size: size_of::<D3dNtHalGlobalDriverData>() as u32,
        hw_caps: D3dNtHalDeviceDescV1 {
            dw_size: size_of::<D3dNtHalDeviceDescV1>() as u32,
            dw_flags: D3DDD_ALL,
            // D3DCOLOR_RGB
            dcm_color_model: 2,
            // FLOATTLVERTEX, EXECUTESYSTEMMEMORY, TLVERTEXSYSTEMMEMORY, TEXTUREVIDEOMEMORY,
            // DRAWPRIMTLVERTEX, CANRENDERAFTERFLIP, DRAWPRIMITIVES2, DRAWPRIMITIVES2EX,
            // HWTRANSFORMANDLIGHT, HWRASTERIZATION
            dw_dev_caps: 0x1
                | 0x10
                | 0x40
                | 0x200
                | 0x400
                | 0x800
                | 0x2000
                | 0x8000
                | 0x1_0000
                | 0x8_0000,
            dtc_transform_caps: [8, 1],
            b_clipping: TRUE,
            // Point, spot and directional, RGB, eight lights
            dlc_lighting_caps: [16, 0x7, 1, 8],
            dpc_line_caps: caps,
            dpc_tri_caps: caps,
            dw_device_render_bit_depth: DDBD_16 | DDBD_32,
            dw_device_z_buffer_bit_depth: DDBD_16 | DDBD_32,
            dw_max_buffer_size: 0,
            // XP's older runtime adds 32 scratch vertices before applying its 65535-vertex limit.
            // Keep the advertised count modest since it allocates scratch space up front.
            dw_max_vertex_count: 2048,
        },
        dw_num_vertices: 0,
        dw_num_clip_vertices: 0,
        dw_num_texture_formats: TEXTURE_FORMATS as u32,
        lp_texture_formats: d3d.formats.as_ptr(),
    };
    d3d.callbacks.dw_size = size_of::<D3dNtHalCallbacks>() as u32;
    d3d.callbacks.context_create = Some(context_create);
    d3d.callbacks.context_destroy = Some(context_destroy);
    d3d.callbacks.context_destroy_all = Some(context_destroy_all);
    info.lp_d3d_global_driver_data = (&raw mut d3d.global).cast();
    info.lp_d3d_hal_callbacks = (&raw mut d3d.callbacks).cast();
    // DirectX 8's GetDriverInfo2 requests
    info.dw_flags |= DDHALINFO_GETDRIVERINFO2;
    info.dd_caps.dw_caps |= DDCAPS_3D;
    info.dd_caps.dds_caps |= DDSCAPS_3DDEVICE | DDSCAPS_TEXTURE | DDSCAPS_ZBUFFER | DDSCAPS_MIPMAP;
    info.dd_caps.dw_z_buffer_bit_depths = DDBD_16 | DDBD_32;
    info.dd_caps.dw_num_four_cc_codes = FOUR_CC_CODES.len() as u32;
}

fn extended_caps() -> D3dExtendedCaps {
    D3dExtendedCaps {
        dw_size: size_of::<D3dExtendedCaps>() as u32,
        dw_min_texture_width: 1,
        dw_max_texture_width: 2048,
        dw_min_texture_height: 1,
        dw_max_texture_height: 2048,
        dw_max_texture_repeat: 8192,
        dw_max_texture_aspect_ratio: 2048,
        dw_max_anisotropy: 16,
        // WebGPU clips in clip space, the runtime needn't clip pretransformed vertices
        dv_guard_band_left: -16384.0,
        dv_guard_band_top: -16384.0,
        dv_guard_band_right: 16384.0,
        dv_guard_band_bottom: 16384.0,
        dw_stencil_caps: 0xFF,
        // Eight texture coordinate sets, DONOTSTRIPELEMENTS
        dw_fvf_caps: 8 | 0x8_0000,
        // Every D3DTOP up to DOTPRODUCT3 but PREMODULATE
        dw_texture_op_caps: 0xFF_FFFF & !D3DTEXOPCAPS_PREMODULATE,
        w_max_texture_blend_stages: 8,
        w_max_simultaneous_textures: 8,
        dw_max_active_lights: 8,
        dv_max_vertex_w: 1e10,
        w_max_user_clip_planes: 6,
        w_max_vertex_blend_matrices: 4,
        // TEXGEN, MATERIALSOURCE7, VERTEXFOG, DIRECTIONALLIGHTS, POSITIONALLIGHTS, LOCALVIEWER
        dw_vertex_processing_caps: 0x3F,
        ..D3dExtendedCaps::default()
    }
}

/// The caps of DirectX 8, for the fixed function pipeline without vertex and pixel shaders
fn caps8() -> D3dCaps8 {
    let prim = prim_caps();
    let extended = extended_caps();
    D3dCaps8 {
        device_type: 1,
        // CANRENDERWINDOWED, DYNAMICTEXTURES
        caps2: 0x8_0000 | 0x2000_0000,
        // IMMEDIATE, ONE
        presentation_intervals: 0x8000_0000 | 0x1,
        // The DirectX 7 device caps and PUREDEVICE
        dev_caps: 0x1
            | 0x10
            | 0x40
            | 0x200
            | 0x400
            | 0x800
            | 0x2000
            | 0x8000
            | 0x1_0000
            | 0x8_0000
            | 0x10_0000,
        // MASKZ, CULLNONE, CULLCW, CULLCCW, COLORWRITEENABLE, CLIPPLANESCALEDPOINTS, TSSARGTEMP,
        // BLENDOP
        primitive_misc_caps: 0x2 | 0x10 | 0x20 | 0x40 | 0x80 | 0x100 | 0x400 | 0x800,
        // ZTEST, FOGVERTEX, FOGTABLE, MIPMAPLODBIAS, ZBIAS, FOGRANGE, ANISOTROPY, WFOG,
        // ZFOG, COLORPERSPECTIVE
        raster_caps: 0x10
            | 0x80
            | 0x100
            | 0x2000
            | 0x4000
            | 0x1_0000
            | 0x2_0000
            | 0x10_0000
            | 0x20_0000
            | 0x40_0000,
        z_cmp_caps: prim.dw_z_cmp_caps,
        src_blend_caps: prim.dw_src_blend_caps,
        dest_blend_caps: prim.dw_dest_blend_caps,
        alpha_cmp_caps: prim.dw_alpha_cmp_caps,
        // Gouraud color, specular, alpha and fog
        shade_caps: 0x8 | 0x200 | 0x4000 | 0x8_0000,
        // PERSPECTIVE, POW2, ALPHA, ALPHAPALETTE, PROJECTED, CUBEMAP, MIPMAP, MIPCUBEMAP, CUBEMAP_POW2
        texture_caps: 0x1 | 0x2 | 0x4 | 0x80 | 0x400 | 0x800 | 0x4000 | 0x1_0000 | 0x2_0000,
        // Point, linear and anisotropic minification and magnification, point and linear mipmaps
        texture_filter_caps: 0x700 | 0x3_0000 | 0x700_0000,
        cube_texture_filter_caps: 0x300 | 0x3_0000 | 0x300_0000,
        // WRAP, MIRROR, CLAMP, INDEPENDENTUV
        texture_address_caps: 0x1 | 0x2 | 0x4 | 0x10,
        // TEXTURE, ZTEST, BLEND, ALPHACMP, FOG
        line_caps: 0x1F,
        max_texture_width: extended.dw_max_texture_width,
        max_texture_height: extended.dw_max_texture_height,
        max_texture_repeat: extended.dw_max_texture_repeat,
        max_texture_aspect_ratio: extended.dw_max_texture_aspect_ratio,
        max_anisotropy: extended.dw_max_anisotropy,
        max_vertex_w: extended.dv_max_vertex_w,
        guard_band_left: extended.dv_guard_band_left,
        guard_band_top: extended.dv_guard_band_top,
        guard_band_right: extended.dv_guard_band_right,
        guard_band_bottom: extended.dv_guard_band_bottom,
        stencil_caps: extended.dw_stencil_caps,
        // Eight texture coordinate sets, DONOTSTRIPELEMENTS, PSIZE
        fvf_caps: 8 | 0x8_0000 | 0x10_0000,
        // Every D3DTOP up to LERP but PREMODULATE
        texture_op_caps: 0x3FF_FFFF & !D3DTEXOPCAPS_PREMODULATE,
        max_texture_blend_stages: 8,
        max_simultaneous_textures: 8,
        // TEXGEN, MATERIALSOURCE7, DIRECTIONALLIGHTS, POSITIONALLIGHTS, LOCALVIEWER, TWEENING
        vertex_processing_caps: 0x1 | 0x2 | 0x8 | 0x10 | 0x20 | 0x40,
        max_active_lights: 8,
        max_user_clip_planes: 6,
        max_vertex_blend_matrices: u32::from(extended.w_max_vertex_blend_matrices),
        max_point_size: 64.0,
        max_primitive_count: 0xF_FFFF,
        max_vertex_index: 0xFF_FFFF,
        max_streams: 8,
        max_stream_stride: 255,
        // No shaders: version 0.0 of each
        vertex_shader_version: 0xFFFE_0000,
        pixel_shader_version: 0xFFFF_0000,
        ..D3dCaps8::default()
    }
}

/// Answers DirectX 8's `GUID_GetDriverInfo2` requests, false for the ones it doesn't know
///
/// # Safety
///
/// The request's buffer starts with its header and holds the header's expected size.
unsafe fn get_driver_info2(data: &mut DdGetDriverInfoData) -> bool {
    if data.lpv_data.is_null()
        || (data.dw_expected_size as usize) < size_of::<DdGetDriverInfo2Data>()
    {
        return false;
    }
    // SAFETY: The buffer holds the header
    let header = unsafe { &*data.lpv_data.cast::<DdGetDriverInfo2Data>() };
    // The request's size is in its header, the outer one is that of the stereo mode request
    let size = header.dw_expected_size as usize;
    let fits = |needed: usize| size >= needed;
    if header.dw_magic != D3DGDI2_MAGIC {
        return false;
    }
    // SAFETY: The buffer holds the header's expected size, checked against each request
    unsafe {
        match header.dw_type {
            D3DGDI2_TYPE_GETD3DCAPS8 => {
                let caps = caps8();
                ptr::copy_nonoverlapping(
                    (&raw const caps).cast::<u8>(),
                    data.lpv_data.cast(),
                    size_of::<D3dCaps8>().min(size),
                );
                data.dw_actual_size = size_of::<D3dCaps8>() as u32;
                data.dd_r_val = DD_OK;
            }
            D3DGDI2_TYPE_GETFORMATCOUNT if fits(size_of::<DdGetFormatCountData>()) => {
                (*data.lpv_data.cast::<DdGetFormatCountData>()).dw_format_count =
                    D3D_FORMATS.len() as u32;
                data.dw_actual_size = size_of::<DdGetFormatCountData>() as u32;
                data.dd_r_val = DD_OK;
            }
            D3DGDI2_TYPE_GETFORMAT if fits(size_of::<DdGetFormatData>()) => {
                let request = &mut *data.lpv_data.cast::<DdGetFormatData>();
                let Some(&(code, operations, _)) =
                    D3D_FORMATS.get(request.dw_format_index as usize)
                else {
                    return false;
                };
                request.format = DdPixelFormat {
                    dw_size: size_of::<DdPixelFormat>() as u32,
                    dw_flags: DDPF_D3DFORMAT,
                    dw_four_cc: code,
                    dw_r_bit_mask: operations,
                    ..DdPixelFormat::default()
                };
                data.dw_actual_size = size_of::<DdGetFormatData>() as u32;
                data.dd_r_val = DD_OK;
            }
            // The runtime's DirectX version, the driver is the same for all
            D3DGDI2_TYPE_DXVERSION => {
                data.dw_actual_size = (size_of::<DdGetDriverInfo2Data>() + 8) as u32;
                data.dd_r_val = DD_OK;
            }
            _ => return false,
        }
        true
    }
}

/// Copies a structure into DirectDraw's buffer, no more than it expects
///
/// # Safety
///
/// The request's buffer holds its expected size.
unsafe fn answer<T>(data: &mut DdGetDriverInfoData, value: &T) {
    let size = size_of::<T>().min(data.dw_expected_size as usize);
    // SAFETY: The buffer holds the expected size
    unsafe {
        ptr::copy_nonoverlapping((value as *const T).cast::<u8>(), data.lpv_data.cast(), size)
    };
    data.dw_actual_size = size_of::<T>() as u32;
    data.dd_r_val = DD_OK;
}

/// Answers the Direct3D requests of `DdGetDriverInfo`, false for the ones it doesn't know
///
/// # Safety
///
/// DirectDraw's request of a PDEV.
pub(crate) unsafe fn get_driver_info(data: &mut DdGetDriverInfoData) -> bool {
    let guid = data.guid_info;
    // SAFETY: The buffers hold the expected sizes
    unsafe {
        if guid == GUID_D3D_CALLBACKS3 {
            answer(
                data,
                &D3dNtHalCallbacks3 {
                    dw_size: size_of::<D3dNtHalCallbacks3>() as u32,
                    dw_flags: D3DHAL3_CB32_CLEAR2
                        | D3DHAL3_CB32_VALIDATETEXTURESTAGESTATE
                        | D3DHAL3_CB32_DRAWPRIMITIVES2,
                    clear2: Some(clear2),
                    lpv_reserved: ptr::null(),
                    validate_texture_stage_state: Some(validate_texture_stage_state),
                    draw_primitives2: Some(draw_primitives2),
                },
            );
        } else if guid == GUID_D3D_EXTENDED_CAPS {
            answer(data, &extended_caps());
        } else if guid == GUID_Z_PIXEL_FORMATS {
            let formats = ZFormats {
                count: Z_FORMATS as u32,
                formats: Z_PIXEL_FORMATS,
            };
            answer(data, &formats);
        } else if guid == GUID_MISCELLANEOUS2_CALLBACKS {
            answer(
                data,
                &DdMiscellaneous2Callbacks {
                    dw_size: size_of::<DdMiscellaneous2Callbacks>() as u32,
                    dw_flags: DDHAL_MISC2CB32_CREATESURFACEEX
                        | DDHAL_MISC2CB32_GETDRIVERSTATE
                        | DDHAL_MISC2CB32_DESTROYDDLOCAL,
                    alpha_blt: ptr::null(),
                    create_surface_ex: Some(create_surface_ex),
                    get_driver_state: Some(get_driver_state),
                    destroy_dd_local: Some(destroy_dd_local),
                },
            );
        } else if guid == GUID_GET_DRIVER_INFO2 {
            return get_driver_info2(data);
        } else if guid == GUID_D3D_PARSE_UNKNOWN_COMMAND_CALLBACK {
            // The page knows every command it is sent
            data.dd_r_val = DD_OK;
        } else {
            return false;
        }
    }
    true
}

/// The command buffer of the callbacks
///
/// # Safety
///
/// No other use of the buffer is alive, DirectDraw serializes the callbacks.
unsafe fn buffer<'a>() -> &'a mut [u32; BUFFER_WORDS] {
    // SAFETY: The caller has the buffer to itself
    unsafe { &mut *(&raw mut BUFFER).cast::<[u32; BUFFER_WORDS]>() }
}

/// Sends a command of a few words, its status and the words with what the page wrote back
///
/// # Safety
///
/// Kernel mode, see [`buffer`].
unsafe fn send<const N: usize>(words: [u32; N]) -> (u32, [u32; N]) {
    // SAFETY: The caller has the buffer to itself
    let buffer = unsafe { buffer() };
    let mut command = Command::new(buffer);
    let _ = command.push_all(&words);
    // SAFETY: The command is in the driver's resident data
    let status = unsafe { gdi::call(&command) };
    // The page may have written result words during the call
    let mut out = [0; N];
    out.copy_from_slice(&buffer[..N]);
    (status, out)
}

/// Tries to show a fullscreen target without touching its VRAM. Kernel mode.
pub(crate) unsafe fn present(pdev: &mut Pdev, address: u32) -> bool {
    // SAFETY: Kernel mode, the backdoor is the page's.
    let done = pdev.d3d.used && unsafe { send([GPU_OP_D3D_PRESENT, address]) }.0 == V86_GPU_DONE;
    pdev.d3d.presented |= done;
    done
}

/// Discards a desktop shadow on a mode change. Kernel mode.
pub(crate) unsafe fn reset_display(pdev: &mut Pdev) {
    if pdev.d3d.presented {
        // SAFETY: Kernel mode, the backdoor is the page's.
        unsafe { send([GPU_OP_D3D_RESET_DISPLAY]) };
        pdev.d3d.presented = false;
    }
}

/// Synchronizes a VRAM range for CPU access. Returns false if a nonblocking request is pending
/// or the wait reaches [`FENCE_TIMEOUT_MS`].
///
/// # Safety
///
/// Kernel mode.
pub(crate) unsafe fn access(pdev: &mut Pdev, span: Span, write: bool, wait: bool) -> bool {
    if !pdev.d3d.used || span.row_bytes == 0 {
        return true;
    }
    // SAFETY: Kernel mode
    let (status, words) = unsafe {
        send([
            GPU_OP_D3D_ACCESS,
            span.offset,
            span.row_bytes,
            u32::from(write && wait),
            0,
            span.rows,
            span.pitch,
        ])
    };
    if status == V86_GPU_PUNT {
        pdev.d3d.used = false;
    }
    let fence = words[D3D_ACCESS_FENCE];
    // SAFETY: Kernel mode, the backdoor is the page's.
    if fence != 0 && !wait && unsafe { port::call(V86_CMD_GPU_FENCE, fence) } == 0 {
        return false;
    }
    if !wait && write {
        // Mark the surface dirty only once the application can actually write to it.
        // SAFETY: Kernel mode.
        return unsafe { access(pdev, span, true, true) };
    }
    if fence == 0 || !wait {
        return true;
    }
    let (mut frequency, mut start) = (0, 0);
    // SAFETY: Kernel mode
    unsafe {
        EngQueryPerformanceFrequency(&mut frequency);
        EngQueryPerformanceCounter(&mut start);
    }
    let mut poll = 0_u32;
    loop {
        // SAFETY: Kernel mode, the backdoor is the page's
        if fence == 0 || unsafe { port::call(V86_CMD_GPU_FENCE, fence) } != 0 {
            return true;
        }
        if poll >= FENCE_SPINS {
            let mut now = 0;
            // SAFETY: Kernel mode
            unsafe { EngQueryPerformanceCounter(&mut now) };
            if (now - start) * 1000 >= FENCE_TIMEOUT_MS * frequency {
                return false;
            }
            // SAFETY: Kernel mode
            unsafe { halt() };
        }
        poll = poll.saturating_add(1);
    }
}

/// Waits for the next interrupt, which gives the page the browser's thread to complete a fence
/// instead of v86 running polls. False with interrupts disabled, when no interrupt would come.
///
/// # Safety
///
/// Kernel mode.
unsafe fn halt() -> bool {
    let flags: u32;
    // SAFETY: Reads EFLAGS through the stack
    unsafe { asm!("pushfd", "pop {}", out(reg) flags, options(nomem, preserves_flags)) };
    if flags & EFLAGS_IF == 0 {
        return false;
    }
    // SAFETY: Kernel mode, interrupts are enabled so one ends the halt
    unsafe { asm!("hlt", options(nostack, preserves_flags)) };
    true
}

/// [`access`] for a surface GDI draws, when it is in VRAM
///
/// # Safety
///
/// Kernel mode.
pub(crate) unsafe fn access_surface(pdev: &mut Pdev, surface: &Surface, write: bool) {
    if surface.kind == GPU_SURFACE_VRAM {
        let span = Span {
            offset: surface.address,
            row_bytes: surface.width * surface.bpp / 8,
            rows: surface.height,
            pitch: surface.pitch.unsigned_abs(),
        };
        // GDI has no way to say the GPU is still drawing, it waits until the page is done
        // SAFETY: Kernel mode
        while !unsafe { access(pdev, span, write, true) } {}
    }
}

/// The rectangle of VRAM a surface takes: rows of bytes a pitch apart
#[derive(Clone, Copy)]
pub(crate) struct Span {
    offset: u32,
    row_bytes: u32,
    rows: u32,
    pitch: u32,
}

/// The VRAM a surface takes
///
/// # Safety
///
/// The surface is valid.
pub(crate) unsafe fn vram_span(pdev: &Pdev, local: *mut DdSurfaceLocal) -> Option<Span> {
    // SAFETY: DirectDraw passes valid surfaces with their global parts
    unsafe {
        let local = local.as_ref()?;
        let global = local.lp_gbl.as_ref()?;
        if local.dds_caps & DDSCAPS_SYSTEMMEMORY != 0 {
            return None;
        }
        let offset = global.fp_vid_mem as u32;
        // Buffers and DXT blocks are linear, their size in the pitch's place
        let linear = |size: u32| Span {
            offset,
            row_bytes: size,
            rows: 1,
            pitch: size,
        };
        Some(match surface_format(pdev, local) {
            _ if local.dds_caps & DDSCAPS_EXECUTEBUFFER != 0 => linear(global.l_pitch as u32),
            Some(format) if bytes_per_pixel(format) == 0 => {
                linear(dxt_size(format, global.w_width, global.w_height))
            }
            format => Span {
                offset,
                row_bytes: global.w_width * format.map_or(pdev.mode.bpp / 8, bytes_per_pixel),
                rows: global.w_height,
                pitch: global.l_pitch.unsigned_abs(),
            },
        })
    }
}

/// # Safety
///
/// The surface is valid.
unsafe fn handle(local: &DdSurfaceLocal) -> u32 {
    // SAFETY: Surfaces of DirectX 7 and later have their more part
    unsafe { local.lp_surf_more.as_ref() }.map_or(0, |more| more.dw_surface_handle)
}

/// The attached surfaces of a surface
///
/// # Safety
///
/// The surface is valid.
unsafe fn attached(local: &DdSurfaceLocal) -> impl Iterator<Item = *mut DdSurfaceLocal> {
    let mut link = local.lp_attach_list;
    core::iter::from_fn(move || {
        // SAFETY: DirectDraw's attach lists are valid while their surfaces are
        let entry = unsafe { link.as_ref()? };
        link = entry.lp_link;
        Some(entry.lp_attached)
    })
}

/// The DDSCAPS2 bits of a surface
///
/// # Safety
///
/// The surface is valid.
unsafe fn caps2(local: &DdSurfaceLocal) -> u32 {
    // SAFETY: Surfaces of DirectX 7 and later have their more part
    unsafe { local.lp_surf_more.as_ref() }.map_or(0, |more| more.dds_caps_ex[0])
}

/// The mip level below a surface: attached to it, of the same cube face
///
/// # Safety
///
/// The surface is valid.
unsafe fn next_mip(local: &DdSurfaceLocal) -> Option<*mut DdSurfaceLocal> {
    // SAFETY: DirectDraw's attach lists hold valid surfaces
    unsafe {
        let face = caps2(local) & DDSCAPS2_CUBEMAP_ALLFACES;
        attached(local).find(|&s| {
            s.as_ref().is_some_and(|s| {
                let c = caps2(s);
                s.dds_caps & DDSCAPS_MIPMAP != 0
                    && (c & DDSCAPS2_MIPMAPSUBLEVEL != 0 || c & DDSCAPS2_CUBEMAP == 0)
                    && c & DDSCAPS2_CUBEMAP_ALLFACES == face
            })
        })
    }
}

/// Tells the page about a surface tree, each surface once: textures with their mip levels and cube
/// faces, then flipping chains and attached Z buffers
///
/// # Safety
///
/// Kernel mode, the surfaces are valid.
unsafe fn register(
    pdev: &mut Pdev,
    dd_local: usize,
    surface: *mut DdSurfaceLocal,
    seen: &mut [usize; MAX_SURFACES],
    count: &mut usize,
) {
    if surface.is_null() || seen[..*count].contains(&(surface as usize)) || *count == MAX_SURFACES {
        return;
    }
    seen[*count] = surface as usize;
    *count += 1;
    // SAFETY: DirectDraw passes valid surfaces
    unsafe {
        let local = &*surface;
        let global = &*local.lp_gbl;
        let caps = local.dds_caps;
        let system = caps & DDSCAPS_SYSTEMMEMORY != 0;
        // CreateSurfaceEx announces destroyed system memory surfaces with a null address
        if system && global.fp_vid_mem == 0 {
            send([GPU_OP_D3D_DESTROY, dd_local as u32, handle(local), 0]);
            return;
        }
        let mut flags = 0;
        for (cap, flag) in [
            (DDSCAPS_TEXTURE, GPU_D3D_TEXTURE),
            (DDSCAPS_3DDEVICE, GPU_D3D_RENDER_TARGET),
            (DDSCAPS_ZBUFFER, GPU_D3D_Z_BUFFER),
            (DDSCAPS_EXECUTEBUFFER, GPU_D3D_BUFFER),
        ] {
            if caps & cap != 0 {
                flags |= flag;
            }
        }
        if flags & GPU_D3D_TEXTURE != 0 && caps2(local) & DDSCAPS2_CUBEMAP != 0 {
            flags |= GPU_D3D_CUBE;
        }
        let key = if local.dw_flags & DDRAWISURF_HASCKEYSRCBLT != 0 {
            flags |= GPU_D3D_COLOR_KEY;
            local.ddck_ck_src_blt.low
        } else {
            0
        };
        // Vertex and index buffers are bytes, as many as their linear size
        let (format, width, height) = if flags & GPU_D3D_BUFFER != 0 {
            (Some(GPU_FORMAT_BUFFER), global.l_pitch as u32, 1)
        } else {
            (surface_format(pdev, local), global.w_width, global.w_height)
        };
        if let (true, Some(format)) = (flags != 0, format) {
            if pdev.d3d.presented
                && let Some(span) = vram_span(pdev, surface)
            {
                while !access(pdev, span, false, true) {}
            }

            let mut command = Command::new(buffer());
            let _ = command.push_all(&[
                GPU_OP_D3D_SURFACE,
                dd_local as u32,
                handle(local),
                surface as u32,
                flags,
                format,
                width,
                height,
                if system {
                    GPU_SURFACE_GUEST
                } else {
                    GPU_SURFACE_VRAM
                },
                global.fp_vid_mem as u32,
                global.l_pitch as u32,
                key,
                0,
            ]);
            // The faces of a cube map, +X first, the surface itself
            let mut faces = [ptr::null_mut(); 6];
            faces[0] = surface;
            if flags & GPU_D3D_CUBE != 0 {
                for face in attached(local) {
                    let bits = face.as_ref().map_or(0, |f| caps2(f));
                    if bits & DDSCAPS2_MIPMAPSUBLEVEL == 0 && bits & DDSCAPS2_CUBEMAP_ALLFACES != 0
                    {
                        let index = ((bits & DDSCAPS2_CUBEMAP_ALLFACES)
                            / DDSCAPS2_CUBEMAP_POSITIVEX)
                            .trailing_zeros() as usize;
                        faces[index.min(5)] = face;
                    }
                }
            }
            // Each face with its mip levels, each level attached to the one before. The level count
            // bounds the walk, also of a malformed chain.
            let mut levels = 0;
            'faces: for (index, &face) in faces.iter().enumerate() {
                if face.is_null() || flags & GPU_D3D_TEXTURE == 0 && index > 0 {
                    break;
                }
                let mut level = face;
                loop {
                    if level != surface {
                        let level_local = &*level;
                        let level_global = &*level_local.lp_gbl;
                        if levels == D3D_MAX_LEVELS
                            || command
                                .push_all(&[
                                    handle(level_local),
                                    level as u32,
                                    level_global.fp_vid_mem as u32,
                                    level_global.l_pitch as u32,
                                    level_global.w_width,
                                    level_global.w_height,
                                ])
                                .is_none()
                        {
                            break 'faces;
                        }
                        if *count < MAX_SURFACES {
                            seen[*count] = level as usize;
                            *count += 1;
                        }
                        levels += 1;
                    }
                    match next_mip(&*level) {
                        Some(next) if flags & GPU_D3D_TEXTURE != 0 && next != level => level = next,
                        _ => break,
                    }
                }
            }
            command.set(D3D_SURFACE_HEADER_WORDS - 1, levels as u32);
            gdi::call(&command);
            if !system {
                pdev.d3d.used = true;
            }
        }
        for next in attached(local) {
            register(pdev, dd_local, next, seen, count);
        }
    }
}

unsafe extern "system" fn create_surface_ex(data: *mut DdCreateSurfaceExData) -> u32 {
    // SAFETY: DirectDraw passes the surface and the DirectDraw object of its process
    unsafe {
        let data = &mut *data;
        let pdev = pdev((*(*data.lp_dd_lcl).lp_gbl).dhpdev);
        let mut seen = [0; MAX_SURFACES];
        let mut count = 0;
        register(
            pdev,
            data.lp_dd_lcl as usize,
            data.lp_dd_s_lcl,
            &mut seen,
            &mut count,
        );
        data.dd_r_val = DD_OK;
    }
    DDHAL_DRIVER_HANDLED
}

unsafe extern "system" fn destroy_dd_local(data: *mut DdDestroyDdLocalData) -> u32 {
    // SAFETY: DirectDraw passes the DirectDraw object of a process
    unsafe {
        let data = &mut *data;
        let pdev = pdev((*(*data.p_dd_lcl).lp_gbl).dhpdev);
        sync_display(pdev);
        send([GPU_OP_D3D_DESTROY, data.p_dd_lcl as u32, 0, 0]);
        data.dd_r_val = DD_OK;
    }
    DDHAL_DRIVER_HANDLED
}

unsafe fn sync_display(pdev: &mut Pdev) {
    if !pdev.d3d.presented {
        return;
    }
    // SAFETY: Kernel mode, the VBE belongs to the adapter.
    unsafe {
        let span = Span {
            offset: u32::from(v86::vbe::read(v86::vbe::Y_OFFSET)) * pdev.mode.pitch,
            row_bytes: pdev.mode.width * pdev.mode.bpp / 8,
            rows: pdev.mode.height,
            pitch: pdev.mode.pitch,
        };
        while !access(pdev, span, false, true) {}
    }
}

/// Forgets a VRAM surface that DirectDraw destroys
///
/// # Safety
///
/// Kernel mode, the surface is valid.
pub(crate) unsafe fn destroy_surface(pdev: &mut Pdev, local: *mut DdSurfaceLocal) {
    if pdev.d3d.used {
        // SAFETY: Kernel mode
        unsafe {
            if pdev.d3d.presented
                && let Some(span) = vram_span(pdev, local)
                && span.offset == u32::from(v86::vbe::read(v86::vbe::Y_OFFSET)) * pdev.mode.pitch
            {
                sync_display(pdev);
            }
            send([GPU_OP_D3D_DESTROY, 0, 0, local as u32]);
        }
    }
}

/// A surface's new source color key, for COLORKEYENABLE
///
/// # Safety
///
/// Kernel mode.
pub(crate) unsafe fn color_key(pdev: &mut Pdev, local: *mut DdSurfaceLocal, key: u32) {
    if pdev.d3d.used {
        // SAFETY: Kernel mode
        unsafe { send([GPU_OP_D3D_COLOR_KEY, local as u32, 1, key]) };
    }
}

/// Direct3D's state queries of DirectX 7, which the runtime answers itself without them
unsafe extern "system" fn get_driver_state(data: *mut DdGetDriverStateData) -> u32 {
    // SAFETY: DirectDraw passes the request
    unsafe { (*data).dd_r_val = DDERR_UNSUPPORTED };
    DDHAL_DRIVER_HANDLED
}

unsafe extern "system" fn context_create(data: *mut D3dContextCreateData) -> u32 {
    // SAFETY: Direct3D passes the DirectDraw object and the render target of the new context
    unsafe {
        let data = &mut *data;
        NEXT_CONTEXT = NEXT_CONTEXT.wrapping_add(1).max(1);
        let id = NEXT_CONTEXT;
        let target = data.lp_dd_s_lcl.as_ref().map_or(0, |s| handle(s));
        let zbuffer = data.lp_dd_sz_lcl.as_ref().map_or(0, |s| handle(s));
        let (status, _) = send([
            GPU_OP_D3D_CONTEXT,
            id,
            data.lp_dd_lcl as u32,
            data.dw_pid,
            target,
            zbuffer,
            // The interface version of the runtime, until it becomes the context's handle
            data.dwh_context as u32,
        ]);
        data.dwh_context = id as usize;
        data.ddrval = if status == V86_GPU_DONE {
            DD_OK
        } else {
            DDERR_GENERIC
        };
    }
    DDHAL_DRIVER_HANDLED
}

unsafe extern "system" fn context_destroy(data: *mut D3dContextDestroyData) -> u32 {
    // SAFETY: Direct3D passes a context of this driver
    unsafe {
        let data = &mut *data;
        send([GPU_OP_D3D_CONTEXT_DESTROY, data.dwh_context as u32, 0]);
        data.ddrval = DD_OK;
    }
    DDHAL_DRIVER_HANDLED
}

unsafe extern "system" fn context_destroy_all(data: *mut D3dContextDestroyAllData) -> u32 {
    // SAFETY: Direct3D passes the process
    unsafe {
        let data = &mut *data;
        send([GPU_OP_D3D_CONTEXT_DESTROY, 0, data.dw_pid]);
        data.ddrval = DD_OK;
    }
    DDHAL_DRIVER_HANDLED
}

unsafe extern "system" fn validate_texture_stage_state(
    data: *mut D3dValidateTextureStageStateData,
) -> u32 {
    // SAFETY: Direct3D passes the request, the page renders every stage setup in one pass
    unsafe {
        (*data).dw_num_passes = 1;
        (*data).ddrval = DD_OK;
    }
    DDHAL_DRIVER_HANDLED
}

unsafe extern "system" fn clear2(data: *mut D3dClear2Data) -> u32 {
    // SAFETY: Direct3D passes a context of this driver with its rectangles
    unsafe {
        let data = &mut *data;
        let (status, _) = send([
            GPU_OP_D3D_CLEAR,
            data.dwh_context as u32,
            data.dw_flags,
            data.dw_fill_color,
            data.dv_fill_depth.to_bits(),
            data.dw_fill_stencil,
            data.lp_rects as u32,
            data.dw_num_rects,
        ]);
        data.ddrval = if status == V86_GPU_DONE {
            DD_OK
        } else {
            DDERR_GENERIC
        };
    }
    DDHAL_DRIVER_HANDLED
}

unsafe extern "system" fn draw_primitives2(data: *mut D3dDrawPrimitives2Data) -> u32 {
    // SAFETY: Direct3D passes a context of this driver with buffers of the calling process
    unsafe {
        let data = &mut *data;
        let commands = data.lp_dd_commands.as_ref().map_or(0, |s| {
            (*s.lp_gbl).fp_vid_mem + data.dw_command_offset as usize
        });
        let vertices = if data.dw_flags & D3DHALDP2_USERMEMVERTICES != 0 {
            data.lp_vertices as usize
        } else {
            data.lp_vertices
                .cast::<DdSurfaceLocal>()
                .as_ref()
                .map_or(0, |s| (*s.lp_gbl).fp_vid_mem)
        };
        let vertices = if vertices == 0 {
            0
        } else {
            vertices + data.dw_vertex_offset as usize
        };
        let (status, words) = send([
            GPU_OP_D3D_DRAW,
            data.dwh_context as u32,
            data.dw_flags,
            data.dw_vertex_type,
            commands as u32,
            data.dw_command_length,
            vertices as u32,
            data.dw_vertex_length,
            data.lpdw_r_states as u32,
            0,
        ]);
        // The page reports the command it stopped at from the commands' start, the runtime counts
        // from the buffer's
        data.ddrval = match status {
            V86_GPU_DONE => DD_OK,
            V86_GPU_INVALID => {
                data.dw_error_offset = words[D3D_DRAW_ERROR] + data.dw_command_offset;
                D3DERR_COMMAND_UNPARSED
            }
            _ => DDERR_GENERIC,
        };
    }
    DDHAL_DRIVER_HANDLED
}
