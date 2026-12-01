/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Direct3D 9 cases with the fixed function pipeline: the runtime of DirectX 9.0c on the
//! driver's DirectX 8.1 level DDI. The cases Direct3D 8 has run through the methods of [`NINE`],
//! then what Direct3D 9 changed: sampler states, stream offsets, the base vertex of indexed draws,
//! vertex declarations and color fills.

use std::ffi::c_void;
use std::ptr;

use crate::Report;
use crate::d3d::*;
use crate::d3d8::{Api, Test, run_with};
use crate::ddraw::Object;

const D3DFMT_INDEX16: u32 = 101;
const D3DPOOL_DEFAULT: u32 = 0;
const D3DUSAGE_WRITEONLY: u32 = 0x8;
const TEXF_LINEAR: u32 = 2;

// The methods of IDirect3DDevice9 in d3d9.h that only the Direct3D 9 cases use, NINE has the others
const DEVICE_CREATE_VERTEX_BUFFER: usize = 26;
const DEVICE_CREATE_INDEX_BUFFER: usize = 27;
const DEVICE_COLOR_FILL: usize = 35;
const DEVICE_DRAW_PRIMITIVE: usize = 81;
const DEVICE_DRAW_INDEXED_PRIMITIVE: usize = 82;
const DEVICE_CREATE_VERTEX_DECLARATION: usize = 86;
const DEVICE_SET_VERTEX_DECLARATION: usize = 87;
const DEVICE_SET_STREAM_SOURCE: usize = 100;
const DEVICE_SET_INDICES: usize = 104;
// IDirect3DVertexBuffer9 and IDirect3DIndexBuffer9
const BUFFER_LOCK: usize = 11;
const BUFFER_UNLOCK: usize = 12;

// D3DDECLTYPE and D3DDECLUSAGE
const DECLTYPE_FLOAT3: u8 = 2;
const DECLTYPE_D3DCOLOR: u8 = 4;
const DECLTYPE_UNUSED: u8 = 17;
const DECLUSAGE_POSITION: u8 = 0;
const DECLUSAGE_COLOR: u8 = 10;

#[link(name = "d3d9")]
unsafe extern "system" {
    fn Direct3DCreate9(version: u32) -> *mut Object;
}

/// The methods of IDirect3D9, IDirect3DDevice9, IDirect3DSurface9 and IDirect3DTexture9 in d3d9.h
const NINE: Api = Api {
    version: 9,
    create: Direct3DCreate9,
    sdk_version: 32,
    create_device: 16,
    present: 17,
    get_back_buffer: 18,
    create_texture: 23,
    begin_scene: 41,
    end_scene: 42,
    clear: 43,
    set_transform: 44,
    set_material: 49,
    set_light: 51,
    light_enable: 53,
    set_render_state: 57,
    set_texture: 65,
    set_texture_stage_state: 67,
    set_fvf: 89,
    draw_primitive_up: 83,
    set_sampler_state: Some(69),
    surface_lock_rect: 13,
    surface_unlock_rect: 14,
    texture_lock_rect: 19,
    texture_unlock_rect: 20,
};

/// D3DVERTEXELEMENT9
#[repr(C)]
struct VertexElement {
    stream: u16,
    offset: u16,
    kind: u8,
    method: u8,
    usage: u8,
    usage_index: u8,
}

const fn element(stream: u16, kind: u8, usage: u8) -> VertexElement {
    VertexElement {
        stream,
        offset: 0,
        kind,
        method: 0,
        usage,
        usage_index: 0,
    }
}

/// A buffer of the device in the default pool filled with `data`, a vertex buffer without a
/// format or an index buffer of 16 bit indices
///
/// # Safety
///
/// The device is alive.
unsafe fn buffer<T: Copy>(device: *mut Object, index: bool, data: &[T]) -> *mut Object {
    // SAFETY: Methods of the device and the new buffer
    unsafe {
        let size = size_of_val(data) as u32;
        let mut buffer = ptr::null_mut();
        call!(
            device,
            if index {
                DEVICE_CREATE_INDEX_BUFFER
            } else {
                DEVICE_CREATE_VERTEX_BUFFER
            },
            (u32, u32, u32, u32, *mut *mut Object, *mut c_void),
            size,
            D3DUSAGE_WRITEONLY,
            if index { D3DFMT_INDEX16 } else { 0 },
            D3DPOOL_DEFAULT,
            &mut buffer,
            ptr::null_mut()
        );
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

/// # Safety
///
/// The device is alive.
unsafe fn stream(test: &Test, index: u32, buffer: *mut Object, offset: u32, stride: u32) {
    // SAFETY: A method of the device
    unsafe {
        call!(
            test.device,
            DEVICE_SET_STREAM_SOURCE,
            (u32, *mut Object, u32, u32),
            index,
            buffer,
            offset,
            stride
        )
    };
}

/// # Safety
///
/// The device is alive.
unsafe fn draw_triangles(test: &Test, count: u32) {
    // SAFETY: A method of the device
    unsafe {
        call!(
            test.device,
            DEVICE_DRAW_PRIMITIVE,
            (u32, u32, u32),
            D3DPT_TRIANGLELIST,
            0,
            count
        )
    };
}

/// # Safety
///
/// The device is alive.
unsafe fn dx9_cases(report: &mut Report, test: &Test) {
    let s = SIZE as f32;
    // SAFETY: Each case uses the test's device and releases what it creates
    unsafe {
        let device = test.device;
        test.case(
            report,
            "linear filtering through sampler states",
            |t| {
                // The middle of the 2x2 texture averages its red, green, blue and white texels.
                // Stretched over 960 pixels around the window's middle, so where in a pixel it
                // samples doesn't matter.
                t.set_texture(t.texture);
                t.tss(0, TSS_COLORARG1, TA_TEXTURE);
                t.filter(TEXF_LINEAR);
                t.draw(
                    SCREEN_FVF,
                    &quad(-448.0, -448.0, 512.0, 512.0, 0.5, 0xFFFF_FFFF),
                );
            },
            &[(32, 32, 0x80_8080)],
        );

        // Stream offsets need D3DDEVCAPS2_STREAMOFFSET of a DirectX 9 driver: on this DirectX 8.1 level
        // one the runtime accepts them and sends the stream without, so the draw starts at the
        // buffer's first vertex, a green quad before two red vertices the offset would reach
        let green = quad(16.0, 16.0, 48.0, 48.0, 0.5, 0xFF00_FF00);
        let red = quad(0.0, 0.0, s, s, 0.5, 0xFFFF_0000);
        let mut skipped = green.to_vec();
        skipped.extend_from_slice(&red[..2]);
        let vertices = buffer(device, false, &skipped);
        test.case(
            report,
            "vertex buffer at a stream offset, which the runtime drops",
            |t| {
                call!(t.device, t.api.set_fvf, (u32), SCREEN_FVF);
                let stride = size_of::<Screen>() as u32;
                stream(t, 0, vertices, 2 * stride, stride);
                draw_triangles(t, 2);
            },
            &[(32, 32, 0x00_FF00), (8, 8, BACKGROUND)],
        );

        // 16 bit indices past the base vertex of the draw: a red quad after 100 unused vertices
        let mut many = vec![green[0]; 104];
        for (i, corner) in [(0.0, 0.0), (s, 0.0), (s, s), (0.0, s)]
            .into_iter()
            .enumerate()
        {
            many[100 + i] = Screen {
                x: corner.0 / 2.0,
                y: corner.1 / 2.0,
                color: 0xFFFF_0000,
                ..green[0]
            };
        }
        let indexed = buffer(device, false, &many);
        let indices = buffer(device, true, &[0_u16, 1, 3, 1, 2, 3]);
        test.case(
            report,
            "16 bit indices with a base vertex",
            |t| {
                call!(t.device, t.api.set_fvf, (u32), SCREEN_FVF);
                stream(t, 0, indexed, 0, size_of::<Screen>() as u32);
                call!(t.device, DEVICE_SET_INDICES, (*mut Object), indices);
                call!(
                    t.device,
                    DEVICE_DRAW_INDEXED_PRIMITIVE,
                    (u32, i32, u32, u32, u32, u32),
                    D3DPT_TRIANGLELIST,
                    100,
                    0,
                    4,
                    0,
                    2
                );
            },
            &[(16, 16, 0xFF_0000), (48, 48, BACKGROUND)],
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
        let position_buffer = buffer(device, false, &positions);
        let color_buffer = buffer(device, false, &[0xFF00_00FF_u32; 6]);
        let elements = [
            element(0, DECLTYPE_FLOAT3, DECLUSAGE_POSITION),
            element(1, DECLTYPE_D3DCOLOR, DECLUSAGE_COLOR),
            // D3DDECL_END
            element(0xFF, DECLTYPE_UNUSED, 0),
        ];
        let mut declaration = ptr::null_mut();
        call!(
            device,
            DEVICE_CREATE_VERTEX_DECLARATION,
            (*const VertexElement, *mut *mut Object),
            elements.as_ptr(),
            &mut declaration
        );
        test.case(
            report,
            "two streams through a vertex declaration",
            |t| {
                call!(
                    t.device,
                    DEVICE_SET_VERTEX_DECLARATION,
                    (*mut Object),
                    declaration
                );
                stream(t, 0, position_buffer, 0, 12);
                stream(t, 1, color_buffer, 0, 4);
                draw_triangles(t, 2);
                stream(t, 1, ptr::null_mut(), 0, 0);
            },
            &[(32, 32, 0x00_00FF), (4, 4, BACKGROUND)],
        );

        test.case(
            report,
            "color fill",
            |t| {
                let surface = t.back_buffer();
                if surface.is_null() {
                    return;
                }
                // The left half as a RECT
                let left = [0, 0, 32, SIZE as i32];
                call!(
                    t.device,
                    DEVICE_COLOR_FILL,
                    (*mut Object, *const [i32; 4], u32),
                    surface,
                    &left,
                    0xFFFF_0000
                );
                Object::release(surface);
                // Drawn over what the fill left
                t.draw(SCREEN_FVF, &quad(16.0, 16.0, 48.0, 48.0, 0.5, 0xFF00_FF00));
            },
            &[(4, 4, 0xFF_0000), (32, 32, 0x00_FF00), (60, 4, BACKGROUND)],
        );

        for object in [
            vertices,
            indexed,
            indices,
            position_buffer,
            color_buffer,
            declaration,
        ] {
            Object::release(object);
        }
    }
}

pub fn run(report: &mut Report, bpp: u32) {
    run_with(report, bpp, &NINE, dx9_cases);
}
