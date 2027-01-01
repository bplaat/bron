/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The fixed function boundary between the renderer and the GPU. It only has what the Wii's GX,
//! Direct3D 9's fixed function pipeline and a few WGSL shaders can all do: one vertex format,
//! vertex lighting with at most [`MAX_LIGHTS`] lights, linear fog, a few blend states and
//! textured triangles. Games never see it, they use the scene and the 2D layer.

use std::ops::Range;

use crate::math::{Color, Mat4, Vec3};

#[cfg(target_vendor = "winxp")]
mod d3d9;
#[cfg(target_os = "wii")]
mod gx;
#[cfg(target_os = "wiiu")]
mod gx2;
#[cfg(not(any(target_vendor = "winxp", console)))]
mod webgpu;

#[cfg(target_vendor = "winxp")]
pub(crate) use d3d9::D3d9 as ActiveBackend;
#[cfg(target_os = "wii")]
pub(crate) use gx::Gx as ActiveBackend;
#[cfg(target_os = "wiiu")]
pub(crate) use gx2::Gx2 as ActiveBackend;
#[cfg(not(any(target_vendor = "winxp", console)))]
pub(crate) use webgpu::{CustomSource, WebGpu as ActiveBackend};

/// The most lights that light one draw.
pub const MAX_LIGHTS: usize = 4;

/// The one vertex format of every mesh.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    /// The position in model space.
    pub position: [f32; 3],
    /// The normal in model space, with a length of one.
    pub normal: [f32; 3],
    /// The vertex color, multiplied with the material color.
    pub color: Color,
    /// The texture coordinate.
    pub uv: [f32; 2],
}

/// RGBA8 sRGB pixels with straight alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextureData {
    /// The width in pixels.
    pub(crate) width: u32,
    /// The height in pixels.
    pub(crate) height: u32,
    /// The tightly packed pixels, the red byte first.
    pub(crate) pixels: Vec<u8>,
    /// Whether the texture repeats outside 0 to 1, otherwise it clamps.
    pub(crate) repeat: bool,
    /// Whether the texture is smoothed, otherwise its pixels stay sharp.
    pub(crate) smooth: bool,
}

/// How a draw mixes with what is behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Blend {
    /// It replaces what is behind it.
    #[default]
    Opaque,
    /// It mixes with its alpha.
    Alpha,
    /// It adds its light, for glows and particles.
    Additive,
}

/// The fixed function state of a draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MaterialState {
    /// The color the vertex colors and texture are multiplied with.
    pub(crate) color: Color,
    /// Whether the lights light it, otherwise it shows its color as is.
    pub(crate) lit: bool,
    /// Whether texels with less than half alpha are left out.
    pub(crate) cutout: bool,
    /// Whether the fog covers it.
    pub(crate) fog: bool,
    /// How it mixes with what is behind it.
    pub(crate) blend: Blend,
    /// Whether it is hidden behind nearer draws.
    pub(crate) depth_test: bool,
    /// Whether it hides farther draws.
    pub(crate) depth_write: bool,
    /// Whether back faces are left out, front faces turn counterclockwise.
    pub(crate) cull: bool,
    /// The texture coordinate scale in X and Y and offset in X and Y.
    pub(crate) uv_transform: [f32; 4],
}

impl Default for MaterialState {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            lit: true,
            cutout: false,
            fog: true,
            blend: Blend::Opaque,
            depth_test: true,
            depth_write: true,
            cull: true,
            uv_transform: [1.0, 1.0, 0.0, 0.0],
        }
    }
}

impl MaterialState {
    /// The state of the 2D layer: unlit, without fog, depth or culling, blended.
    pub(crate) const fn screen() -> Self {
        Self {
            color: Color::WHITE,
            lit: false,
            cutout: false,
            fog: false,
            blend: Blend::Alpha,
            depth_test: false,
            depth_write: false,
            cull: false,
            uv_transform: [1.0, 1.0, 0.0, 0.0],
        }
    }
}

/// A light of the [`Environment`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Light {
    /// Light from far away in a direction, like the sun.
    Directional {
        /// The direction the light shines in.
        direction: Vec3,
        /// The color.
        color: Color,
        /// The strength.
        intensity: f32,
    },
    /// Light from a point that fades out with the distance.
    Point {
        /// The position in world space.
        position: Vec3,
        /// The color.
        color: Color,
        /// The strength.
        intensity: f32,
        /// The distance where the light is gone.
        range: f32,
    },
}

/// Linear distance fog.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// The color.
    pub color: Color,
    /// The distance where the fog starts.
    pub start: f32,
    /// The distance where the fog covers everything.
    pub end: f32,
}

/// The lights and fog of the following draws.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Environment {
    /// The light that lights everything from every side.
    pub(crate) ambient: Color,
    /// The strength of the ambient light.
    pub(crate) ambient_intensity: f32,
    /// At most [`MAX_LIGHTS`] lights.
    pub(crate) lights: Vec<Light>,
    /// The fog, if any.
    pub(crate) fog: Option<Fog>,
    /// Where the camera is, the fog distances start there.
    pub(crate) camera_position: Vec3,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            ambient: Color::WHITE,
            ambient_intensity: 1.0,
            lights: Vec::new(),
            fog: None,
            camera_position: Vec3::ZERO,
        }
    }
}

/// The ambient color and the light colors, from 0 to 1, for the fixed function pipelines that
/// light in gamma space. The ambient light is gamma encoded and each light adds the difference to
/// the gamma encoded sum of both, so surfaces that face away from the lights or straight at one
/// get the colors linear light gives them, and the ones in between come close.
#[cfg(any(target_vendor = "winxp", target_os = "wii"))]
pub(crate) fn gamma_lights(environment: &Environment) -> ([f32; 3], Vec<[f32; 3]>) {
    let linear = |color: Color, intensity: f32| {
        let [r, g, b, _] = color.to_linear();
        [r, g, b].map(|c| c * intensity.max(0.0))
    };
    let encode = |c: f32| c.max(0.0).powf(1.0 / 2.2);
    let ambient = linear(environment.ambient, environment.ambient_intensity);
    let ambient_gamma = ambient.map(encode);
    let lights = environment
        .lights
        .iter()
        .map(|light| {
            let (Light::Directional {
                color, intensity, ..
            }
            | Light::Point {
                color, intensity, ..
            }) = *light;
            let light = linear(color, intensity);
            std::array::from_fn(|i| encode(ambient[i] + light[i]) - ambient_gamma[i])
        })
        .collect();
    (ambient_gamma, lights)
}

/// A rectangle in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// The left edge.
    pub x: f32,
    /// The top edge.
    pub y: f32,
    /// The width.
    pub width: f32,
    /// The height.
    pub height: f32,
}

/// The fixed function GPU interface, each platform has one implementation selected at compile
/// time. Draw state is set like GX does it: calls change the state of the draws that follow.
pub(crate) trait Backend {
    /// A mesh on the GPU.
    type Mesh;
    /// A texture on the GPU.
    type Texture;

    /// Uploads a mesh of triangles.
    fn create_mesh(&mut self, vertices: &[Vertex], indices: &[u32]) -> Self::Mesh;
    /// Uploads a texture.
    fn create_texture(&mut self, texture: &TextureData) -> Self::Texture;
    /// The size of the drawing surface in pixels.
    fn size(&self) -> (u32, u32);
    /// Follows a changed surface size.
    #[cfg_attr(console, allow(dead_code, reason = "console screens keep their size"))]
    fn resize(&mut self);

    /// Starts a frame, false when nothing can be drawn now.
    fn begin(&mut self) -> bool;
    /// The color the frame is cleared with.
    fn clear(&mut self, color: Color);
    /// The part of the surface the following draws go to.
    fn viewport(&mut self, rect: Rect);
    /// The view and projection matrices of the following draws.
    fn camera(&mut self, view: &Mat4, projection: &Mat4);
    /// The lights and fog of the following draws.
    fn environment(&mut self, environment: &Environment);
    /// The state and texture of the following draws.
    fn material(&mut self, state: &MaterialState, texture: Option<&Self::Texture>);
    /// Draws a range of the indices of a mesh once for every model matrix.
    fn draw(&mut self, mesh: &Self::Mesh, range: Range<u32>, transforms: &[Mat4]);
    /// Draws triangles that are only used this frame, in world space.
    fn draw_immediate(&mut self, vertices: &[Vertex]);
    /// Shows the frame.
    fn present(&mut self);
}
