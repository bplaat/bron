/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The Direct3D 3 cases: execute buffers on IDirect3DDevice of the HAL, the path Direct3D Retained
//! Mode draws its meshes with. Materials and matrices through handles, a viewport with a light, and
//! an execute buffer that transforms and lights its vertices and draws them as triangles, in the RGB
//! and the mono color model. Every call's result goes to the log, the picture is read back through a
//! DirectDraw lock.

use std::ffi::c_void;
use std::ptr;

use v86::win32::*;

use crate::Report;
use crate::d3d::*;
use crate::d3d6::{
    IID_IDIRECT3D_HAL_DEVICE, IID_IDIRECTDRAWSURFACE, Light2, Material, Test, lit, ok, query,
};
use crate::d3d7::compare;
use crate::ddraw::Object;

const IID_IDIRECT3D: GUID = GUID(
    0x3bba_0080,
    0x2421,
    0x11cf,
    [0xa3, 0x1a, 0x00, 0xaa, 0x00, 0xb9, 0x33, 0x56],
);

// The methods of IDirect3D, IDirect3DDevice, IDirect3DMaterial, IDirect3DViewport, IDirect3DLight
// and IDirect3DExecuteBuffer
const D3D_CREATE_LIGHT: usize = 5;
const D3D_CREATE_MATERIAL: usize = 6;
const D3D_CREATE_VIEWPORT: usize = 7;
const DEVICE_CREATE_EXECUTE_BUFFER: usize = 6;
const DEVICE_EXECUTE: usize = 8;
const DEVICE_ADD_VIEWPORT: usize = 9;
const DEVICE_DELETE_VIEWPORT: usize = 10;
const DEVICE_CREATE_MATRIX: usize = 15;
const DEVICE_SET_MATRIX: usize = 16;
const DEVICE_DELETE_MATRIX: usize = 18;
const DEVICE_BEGIN_SCENE: usize = 19;
const DEVICE_END_SCENE: usize = 20;
const MATERIAL_SET_MATERIAL: usize = 4;
const MATERIAL_GET_HANDLE: usize = 6;
const VIEWPORT_SET_VIEWPORT: usize = 5;
const VIEWPORT_ADD_LIGHT: usize = 13;
const LIGHT_SET_LIGHT: usize = 4;
const BUFFER_LOCK: usize = 4;
const BUFFER_UNLOCK: usize = 5;
const BUFFER_SET_EXECUTE_DATA: usize = 6;

// D3DOPCODE, D3DTRANSFORMSTATETYPE, D3DLIGHTSTATETYPE and the flags of the instructions
const OP_TRIANGLE: u8 = 3;
const OP_STATETRANSFORM: u8 = 6;
const OP_STATELIGHT: u8 = 7;
const OP_STATERENDER: u8 = 8;
const OP_PROCESSVERTICES: u8 = 9;
const OP_EXIT: u8 = 11;
const TRANSFORMSTATE_WORLD: u32 = 1;
const TRANSFORMSTATE_VIEW: u32 = 2;
const TRANSFORMSTATE_PROJECTION: u32 = 3;
const LIGHTSTATE_MATERIAL: u32 = 1;
const LIGHTSTATE_AMBIENT: u32 = 2;
const LIGHTSTATE_COLORMODEL: u32 = 3;
const PROCESSVERTICES_TRANSFORMLIGHT: u32 = 0;
const TRIFLAG_EDGEENABLETRIANGLE: u16 = 0x700;
const D3DEXECUTE_CLIPPED: u32 = 1;
const D3DDEB_BUFSIZE: u32 = 0x1;
const DDLOCK_READONLY: u32 = 0x10;
const D3DLIGHT_ACTIVE: u32 = 1;
const COLOR_MONO: u32 = 1;
const COLOR_RGB: u32 = 2;

/// D3DVERTEX
#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

/// D3DVIEWPORT
#[repr(C)]
struct Viewport {
    size: u32,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    scale: [f32; 2],
    max: [f32; 2],
    min_z: f32,
    max_z: f32,
}

/// D3DEXECUTEBUFFERDESC
#[repr(C)]
struct BufferDesc {
    size: u32,
    flags: u32,
    caps: u32,
    buffer_size: u32,
    data: *mut c_void,
}

/// D3DEXECUTEDATA
#[repr(C)]
#[derive(Default)]
struct ExecuteData {
    size: u32,
    vertex_offset: u32,
    vertex_count: u32,
    instruction_offset: u32,
    instruction_length: u32,
    hvertex_offset: u32,
    status: [u32; 6],
}

/// An instruction stream: D3DINSTRUCTION headers with their data
#[derive(Default)]
struct Instructions(Vec<u8>);

impl Instructions {
    fn header(&mut self, opcode: u8, size: u8, count: u16) -> &mut Self {
        self.0.extend([opcode, size]);
        self.0.extend(count.to_le_bytes());
        self
    }

    fn words(&mut self, words: &[u32]) -> &mut Self {
        for word in words {
            self.0.extend(word.to_le_bytes());
        }
        self
    }

    /// D3DSTATE pairs of one kind
    fn states(&mut self, opcode: u8, states: &[(u32, u32)]) -> &mut Self {
        self.header(opcode, 8, states.len() as u16);
        for &(state, value) in states {
            self.words(&[state, value]);
        }
        self
    }

    /// D3DTRIANGLEs, whose data starts on 8 bytes like the runtime wants: an empty triangle
    /// instruction pads
    fn triangles(&mut self, triangles: &[[u16; 3]]) -> &mut Self {
        if self.0.len() % 8 != 4 {
            self.header(OP_TRIANGLE, 8, 0);
        }
        self.header(OP_TRIANGLE, 8, triangles.len() as u16);
        for &[a, b, c] in triangles {
            for value in [a, b, c, TRIFLAG_EDGEENABLETRIANGLE] {
                self.0.extend(value.to_le_bytes());
            }
        }
        self
    }
}

/// The objects of the Direct3D 3 interfaces on the test's surfaces
struct Objects {
    d3d: *mut Object,
    device: *mut Object,
    material: *mut Object,
    viewport: *mut Object,
    light: *mut Object,
    buffer: *mut Object,
}

impl Objects {
    /// # Safety
    ///
    /// The objects are alive or null.
    unsafe fn release(&self) {
        // SAFETY: Released once, what the device uses before it
        unsafe {
            if !self.device.is_null() && !self.viewport.is_null() {
                call!(
                    self.device,
                    DEVICE_DELETE_VIEWPORT,
                    (*mut Object),
                    self.viewport
                );
            }
            for object in [
                self.buffer,
                self.light,
                self.viewport,
                self.material,
                self.device,
                self.d3d,
            ] {
                if !object.is_null() {
                    Object::release(object);
                }
            }
        }
    }
}

/// Runs a step, logging its result
fn step(report: &mut Report, bpp: u32, what: &str, result: i32) -> Result<(), String> {
    report.log(&format!(
        "{bpp} bpp Direct3D 3 {what} returns {:08x}",
        result as u32
    ));
    ok(what, result)
}

/// A white quad of D3DVERTEX facing the viewer over the middle half of the target, lit by a
/// directional light on the viewport in a color model, drawn by one execute buffer
///
/// # Safety
///
/// The test's surfaces are alive.
unsafe fn lit_quad(
    report: &mut Report,
    test: &Test,
    objects: &mut Objects,
    model: u32,
) -> Result<(), String> {
    let bpp = test.bpp;
    // SAFETY: COM calls on the test's objects and the ones made here
    unsafe {
        let (d3d, result) = query(test.dd, &IID_IDIRECT3D);
        objects.d3d = d3d;
        step(report, bpp, "QueryInterface IDirect3D", result)?;
        // Direct3D 3's device is an interface of the target's first surface interface
        let (surface, result) = query(test.target, &IID_IDIRECTDRAWSURFACE);
        step(report, bpp, "QueryInterface IDirectDrawSurface", result)?;
        let (device, result) = query(surface, &IID_IDIRECT3D_HAL_DEVICE);
        Object::release(surface);
        objects.device = device;
        step(report, bpp, "QueryInterface IDirect3DHALDevice", result)?;

        step(
            report,
            bpp,
            "IDirect3D::CreateMaterial",
            call!(
                objects.d3d,
                D3D_CREATE_MATERIAL,
                (*mut *mut Object, *mut c_void),
                &mut objects.material,
                ptr::null_mut()
            ),
        )?;
        let material = Material {
            size: size_of::<Material>() as u32,
            diffuse: [1.0; 4],
            ambient: [1.0; 4],
            specular: [0.0; 4],
            emissive: [0.0; 4],
            power: 0.0,
            texture: 0,
            ramp_size: 16,
        };
        step(
            report,
            bpp,
            "IDirect3DMaterial::SetMaterial",
            call!(
                objects.material,
                MATERIAL_SET_MATERIAL,
                (*const Material),
                &material
            ),
        )?;
        let mut material_handle = 0_u32;
        step(
            report,
            bpp,
            "IDirect3DMaterial::GetHandle",
            call!(
                objects.material,
                MATERIAL_GET_HANDLE,
                (*mut Object, *mut u32),
                objects.device,
                &mut material_handle
            ),
        )?;

        step(
            report,
            bpp,
            "IDirect3D::CreateViewport",
            call!(
                objects.d3d,
                D3D_CREATE_VIEWPORT,
                (*mut *mut Object, *mut c_void),
                &mut objects.viewport,
                ptr::null_mut()
            ),
        )?;
        step(
            report,
            bpp,
            "IDirect3DDevice::AddViewport",
            call!(
                objects.device,
                DEVICE_ADD_VIEWPORT,
                (*mut Object),
                objects.viewport
            ),
        )?;
        let half = SIZE as f32 / 2.0;
        let viewport = Viewport {
            size: size_of::<Viewport>() as u32,
            x: 0,
            y: 0,
            width: SIZE,
            height: SIZE,
            scale: [half, half],
            max: [1.0, 1.0],
            min_z: 0.0,
            max_z: 1.0,
        };
        step(
            report,
            bpp,
            "IDirect3DViewport::SetViewport",
            call!(
                objects.viewport,
                VIEWPORT_SET_VIEWPORT,
                (*const Viewport),
                &viewport
            ),
        )?;
        step(
            report,
            bpp,
            "IDirect3D::CreateLight",
            call!(
                objects.d3d,
                D3D_CREATE_LIGHT,
                (*mut *mut Object, *mut c_void),
                &mut objects.light,
                ptr::null_mut()
            ),
        )?;
        let light = Light2 {
            size: size_of::<Light2>() as u32,
            kind: LIGHT_DIRECTIONAL,
            // Grey, the mono model lights with the intensity only
            color: [0.75, 0.75, 0.75, 1.0],
            direction: [0.0, 0.0, 1.0],
            flags: D3DLIGHT_ACTIVE,
            ..Light2::default()
        };
        step(
            report,
            bpp,
            "IDirect3DLight::SetLight",
            call!(objects.light, LIGHT_SET_LIGHT, (*const Light2), &light),
        )?;
        step(
            report,
            bpp,
            "IDirect3DViewport::AddLight",
            call!(
                objects.viewport,
                VIEWPORT_ADD_LIGHT,
                (*mut Object),
                objects.light
            ),
        )?;

        // World, view and projection as identities: the quad's x and y are its place in the viewport
        let mut matrices = [0_u32; 3];
        for matrix in &mut matrices {
            step(
                report,
                bpp,
                "IDirect3DDevice::CreateMatrix",
                call!(objects.device, DEVICE_CREATE_MATRIX, (*mut u32), matrix),
            )?;
            step(
                report,
                bpp,
                "IDirect3DDevice::SetMatrix",
                call!(
                    objects.device,
                    DEVICE_SET_MATRIX,
                    (u32, *const f32),
                    *matrix,
                    identity().as_ptr()
                ),
            )?;
        }

        // The vertices first, then the instructions
        let vertex = |x: f32, y: f32| Vertex {
            position: [x, y, 0.5],
            normal: [0.0, 0.0, -1.0],
            uv: [0.0, 0.0],
        };
        let vertices = [
            vertex(-0.5, 0.5),
            vertex(0.5, 0.5),
            vertex(0.5, -0.5),
            vertex(-0.5, -0.5),
        ];
        let mut instructions = Instructions::default();
        instructions
            .states(
                OP_STATETRANSFORM,
                &[
                    (TRANSFORMSTATE_WORLD, matrices[0]),
                    (TRANSFORMSTATE_VIEW, matrices[1]),
                    (TRANSFORMSTATE_PROJECTION, matrices[2]),
                ],
            )
            .states(
                OP_STATELIGHT,
                &[
                    (LIGHTSTATE_COLORMODEL, model),
                    (LIGHTSTATE_MATERIAL, material_handle),
                    (LIGHTSTATE_AMBIENT, 0),
                ],
            )
            .states(OP_STATERENDER, &[(RS_CULLMODE, 1), (RS_ZENABLE, 1)])
            .header(OP_PROCESSVERTICES, 16, 1)
            .words(&[PROCESSVERTICES_TRANSFORMLIGHT, 0, vertices.len() as u32, 0])
            .triangles(&[[0, 1, 2], [0, 2, 3]])
            .header(OP_EXIT, 0, 0);
        let vertex_bytes = size_of_val(&vertices);
        let size = vertex_bytes + instructions.0.len();
        let desc = BufferDesc {
            size: size_of::<BufferDesc>() as u32,
            flags: D3DDEB_BUFSIZE,
            caps: 0,
            buffer_size: size as u32,
            data: ptr::null_mut(),
        };
        step(
            report,
            bpp,
            "IDirect3DDevice::CreateExecuteBuffer",
            call!(
                objects.device,
                DEVICE_CREATE_EXECUTE_BUFFER,
                (*const BufferDesc, *mut *mut Object, *mut c_void),
                &desc,
                &mut objects.buffer,
                ptr::null_mut()
            ),
        )?;
        let mut locked = BufferDesc {
            size: size_of::<BufferDesc>() as u32,
            flags: 0,
            caps: 0,
            buffer_size: 0,
            data: ptr::null_mut(),
        };
        step(
            report,
            bpp,
            "IDirect3DExecuteBuffer::Lock",
            call!(objects.buffer, BUFFER_LOCK, (*mut BufferDesc), &mut locked),
        )?;
        let data = locked.data.cast::<u8>();
        ptr::copy_nonoverlapping(vertices.as_ptr().cast::<u8>(), data, vertex_bytes);
        ptr::copy_nonoverlapping(
            instructions.0.as_ptr(),
            data.add(vertex_bytes),
            instructions.0.len(),
        );
        step(
            report,
            bpp,
            "IDirect3DExecuteBuffer::Unlock",
            call!(objects.buffer, BUFFER_UNLOCK, ()),
        )?;
        let execute = ExecuteData {
            size: size_of::<ExecuteData>() as u32,
            vertex_offset: 0,
            vertex_count: vertices.len() as u32,
            instruction_offset: vertex_bytes as u32,
            instruction_length: instructions.0.len() as u32,
            ..ExecuteData::default()
        };
        step(
            report,
            bpp,
            "IDirect3DExecuteBuffer::SetExecuteData",
            call!(
                objects.buffer,
                BUFFER_SET_EXECUTE_DATA,
                (*const ExecuteData),
                &execute
            ),
        )?;

        // The other device's clear reaches the page when its batch does: a lock sends it first
        test.clear()?;
        crate::d3d7::locked(test.target, DDLOCK_READONLY, |_, _| ()).ok_or("Lock failed")?;
        step(
            report,
            bpp,
            "IDirect3DDevice::BeginScene",
            call!(objects.device, DEVICE_BEGIN_SCENE, ()),
        )?;
        let executed = step(
            report,
            bpp,
            "IDirect3DDevice::Execute",
            call!(
                objects.device,
                DEVICE_EXECUTE,
                (*mut Object, *mut Object, u32),
                objects.buffer,
                objects.viewport,
                D3DEXECUTE_CLIPPED
            ),
        );
        let ended = step(
            report,
            bpp,
            "IDirect3DDevice::EndScene",
            call!(objects.device, DEVICE_END_SCENE, ()),
        );
        for matrix in matrices {
            call!(objects.device, DEVICE_DELETE_MATRIX, (u32), matrix);
        }
        executed.and(ended)?;
        // The light on white, with no ambient light; the mono model's shades round
        compare(
            test.target,
            bpp,
            &[(32, 32, lit(0xFF_FFFF, [0.75; 3])), (4, 4, BACKGROUND)],
            24,
        )
    }
}

/// # Safety
///
/// The test's surfaces and viewport are alive.
pub(crate) unsafe fn run(report: &mut Report, test: &Test) {
    for (name, model) in [("RGB", COLOR_RGB), ("mono", COLOR_MONO)] {
        let mut objects = Objects {
            d3d: ptr::null_mut(),
            device: ptr::null_mut(),
            material: ptr::null_mut(),
            viewport: ptr::null_mut(),
            light: ptr::null_mut(),
            buffer: ptr::null_mut(),
        };
        // For the replay tests
        let capture = model == COLOR_RGB && test.bpp == 32;
        if capture {
            report.capture(Some("d3d3-execute"));
        }
        // SAFETY: The test's surfaces are alive, the objects are released after
        let result = unsafe { lit_quad(report, test, &mut objects, model) };
        if capture {
            report.capture(None);
        }
        report.check(
            &format!(
                "{} bpp Direct3D 3 execute buffer lit in the {name} color model",
                test.bpp
            ),
            result,
        );
        // SAFETY: Made by the case, released once
        unsafe { objects.release() };
    }
}
