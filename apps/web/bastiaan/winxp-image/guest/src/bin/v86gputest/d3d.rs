/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! What the Direct3D 7 and 8 cases share: the COM call macro, the render and texture stage states
//! both versions number alike, the light and the vertices of the quads they draw.

pub(crate) const SIZE: u32 = 64;
pub(crate) const BACKGROUND: u32 = 0x20_4060;

pub(crate) const D3DCLEAR_TARGET: u32 = 0x1;
pub(crate) const D3DCLEAR_ZBUFFER: u32 = 0x2;
pub(crate) const D3DPT_TRIANGLELIST: u32 = 4;
pub(crate) const D3DFVF_XYZ: u32 = 0x2;
pub(crate) const D3DFVF_XYZRHW: u32 = 0x4;
pub(crate) const D3DFVF_NORMAL: u32 = 0x10;
pub(crate) const D3DFVF_DIFFUSE: u32 = 0x40;
pub(crate) const D3DFVF_TEX1: u32 = 0x100;
pub(crate) const RS_ZENABLE: u32 = 7;
pub(crate) const RS_CULLMODE: u32 = 22;
pub(crate) const RS_LIGHTING: u32 = 137;
pub(crate) const RS_COLORVERTEX: u32 = 141;
pub(crate) const TSS_COLOROP: u32 = 1;
pub(crate) const TSS_COLORARG1: u32 = 2;
pub(crate) const TSS_ALPHAOP: u32 = 4;
pub(crate) const TSS_ALPHAARG1: u32 = 5;
pub(crate) const TOP_SELECTARG1: u32 = 2;
pub(crate) const TA_DIFFUSE: u32 = 0;
pub(crate) const TA_TEXTURE: u32 = 2;
pub(crate) const LIGHT_DIRECTIONAL: u32 = 3;

/// Calls method `$index` of a COM object with the given argument types
macro_rules! call {
    ($object:expr, $index:expr, ($($ty:ty),*) $(, $arg:expr)*) => {
        Object::method::<unsafe extern "system" fn(*mut Object $(, $ty)*) -> i32>($object, $index)(
            $object $(, $arg)*
        )
    };
}

/// D3DLIGHT8, laid out like DirectX 7's D3DLIGHT7
#[repr(C)]
#[derive(Default)]
pub(crate) struct Light {
    pub(crate) kind: u32,
    pub(crate) diffuse: [f32; 4],
    pub(crate) specular: [f32; 4],
    pub(crate) ambient: [f32; 4],
    pub(crate) position: [f32; 3],
    pub(crate) direction: [f32; 3],
    pub(crate) range: f32,
    pub(crate) falloff: f32,
    pub(crate) attenuation: [f32; 3],
    pub(crate) theta: f32,
    pub(crate) phi: f32,
}

/// A pretransformed vertex
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Screen {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) z: f32,
    pub(crate) rhw: f32,
    pub(crate) color: u32,
    pub(crate) u: f32,
    pub(crate) v: f32,
}
pub(crate) const SCREEN_FVF: u32 = D3DFVF_XYZRHW | D3DFVF_DIFFUSE | D3DFVF_TEX1;

/// A vertex for the transforms and lights
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct World {
    pub(crate) position: [f32; 3],
    pub(crate) normal: [f32; 3],
    pub(crate) color: u32,
}
pub(crate) const WORLD_FVF: u32 = D3DFVF_XYZ | D3DFVF_NORMAL | D3DFVF_DIFFUSE;

/// Two triangles from (x0, y0) to (x1, y1), clockwise on the screen, the texture over the whole quad
pub(crate) fn quad(x0: f32, y0: f32, x1: f32, y1: f32, z: f32, color: u32) -> [Screen; 6] {
    let v = |x: f32, y: f32, u: f32, v: f32| Screen {
        x,
        y,
        z,
        rhw: 1.0,
        color,
        u,
        v,
    };
    [
        v(x0, y0, 0.0, 0.0),
        v(x1, y0, 1.0, 0.0),
        v(x0, y1, 0.0, 1.0),
        v(x1, y0, 1.0, 0.0),
        v(x1, y1, 1.0, 1.0),
        v(x0, y1, 0.0, 1.0),
    ]
}

/// The same in clip space for the transforms, facing the viewer
pub(crate) fn world_quad(x0: f32, y0: f32, x1: f32, y1: f32, color: u32) -> [World; 6] {
    let v = |x: f32, y: f32| World {
        position: [x, y, 0.5],
        normal: [0.0, 0.0, -1.0],
        color,
    };
    [
        v(x0, y1),
        v(x1, y1),
        v(x0, y0),
        v(x1, y1),
        v(x1, y0),
        v(x0, y0),
    ]
}

pub(crate) const fn identity() -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}
