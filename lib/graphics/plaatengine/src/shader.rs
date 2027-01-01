/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Custom WGSL shaders that enhance a material on webgpu. The other backends draw the fixed
//! function fields of the material instead, so a custom shader is an enhancement over a look
//! that works everywhere. A shader binds:
//!
//! - `@binding(0)` a uniform that starts with the engine's [`ENGINE_UNIFORMS_WGSL`] block, the
//!   material's own uniforms follow at byte [`CUSTOM_UNIFORMS_OFFSET`]
//! - `@binding(1)` the material's texture as `texture_2d<f32>`, or its [`TextureArray`] as
//!   `texture_2d_array<f32>`, with `@binding(2)` its sampler
//! - `@binding(3)` the material's [`StorageBuffer`] as read-only storage, in the vertex stage
//!
//! Its vertex input is the engine vertex of [`ENGINE_VERTEX_WGSL`], or the custom vertex data of
//! a [`Geometry::custom`](crate::Geometry::custom).

use std::cell::RefCell;
use std::rc::Rc;

use crate::geometry::next_id;
use crate::material::Texture;

/// The WGSL of the engine block at the start of the uniform of a custom shader, declare it and
/// put it first in the uniform struct. The colors are linear, a shader encodes its output with
/// `settings.x` like the fixed function shader does.
pub const ENGINE_UNIFORMS_WGSL: &str = "struct Engine {
    model: mat4x4<f32>,
    view_projection: mat4x4<f32>,
    // xyz: the camera position
    camera: vec4<f32>,
    // rgb: the ambient light
    ambient: vec4<f32>,
    // xyz: the direction towards the first directional light, w: 1 when there is one
    sun_direction: vec4<f32>,
    // rgb: the color times the intensity of that light
    sun_color: vec4<f32>,
    // rgb: the fog color, a: 1 when the material is fogged
    fog_color: vec4<f32>,
    // x: fog start, y: fog end
    fog: vec4<f32>,
    // the material color
    color: vec4<f32>,
    // x: 1 when the output needs gamma encoded colors, yz: the viewport size in pixels
    settings: vec4<f32>,
}";

/// The WGSL vertex inputs of a normal [`Geometry`](crate::Geometry), the normal is scaled by
/// 32767.
pub const ENGINE_VERTEX_WGSL: &str = "@location(0) position: vec3<f32>,
@location(1) normal: vec4<i32>,
@location(2) color: vec4<f32>,
@location(3) uv: vec2<f32>,";

/// The byte offset of the material's own uniforms after the engine block.
pub const CUSTOM_UNIFORMS_OFFSET: usize = 256;

/// A compiled WGSL shader with its vertex and fragment entry points, made with
/// [`shader!`](crate::shader).
#[derive(Clone)]
pub struct Shader(pub(crate) Rc<ShaderAsset>);

#[cfg_attr(
    not(webgpu),
    allow(dead_code, reason = "only webgpu draws custom shaders")
)]
pub(crate) struct ShaderAsset {
    pub(crate) id: usize,
    #[cfg(webgpu)]
    pub(crate) module: bwebgpu::ShaderModuleDescriptor<'static>,
    pub(crate) vertex: &'static str,
    pub(crate) fragment: &'static str,
}

impl Shader {
    /// A shader from the module that [`shader!`](crate::shader) includes.
    #[doc(hidden)]
    #[cfg(webgpu)]
    pub fn compiled(
        module: bwebgpu::ShaderModuleDescriptor<'static>,
        vertex: &'static str,
        fragment: &'static str,
    ) -> Self {
        Self(Rc::new(ShaderAsset {
            id: next_id(),
            module,
            vertex,
            fragment,
        }))
    }

    /// A shader on a backend without custom shaders, materials draw their fixed function look.
    #[doc(hidden)]
    #[cfg(not(webgpu))]
    pub fn compiled(_module: (), vertex: &'static str, fragment: &'static str) -> Self {
        Self(Rc::new(ShaderAsset {
            id: next_id(),
            vertex,
            fragment,
        }))
    }

    /// Whether this backend draws custom shaders, otherwise materials draw their fixed
    /// function look and custom geometries are left out.
    pub const SUPPORTED: bool = cfg!(webgpu);
}

impl PartialEq for Shader {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for Shader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shader")
            .field("vertex", &self.0.vertex)
            .field("fragment", &self.0.fragment)
            .finish()
    }
}

/// Includes a custom shader that [`build::shaders`](crate::build) compiled in the build script
/// of the crate, with its entry points, `vs_main` and `fs_main` when left out.
///
/// ```ignore
/// let water = plaatengine::shader!("water.wgsl", "vs_water", "fs_water");
/// ```
#[macro_export]
macro_rules! shader {
    ($file:literal) => {
        $crate::shader!($file, "vs_main", "fs_main")
    };
    ($file:literal, $vertex:literal, $fragment:literal) => {{
        #[cfg(not(any(target_vendor = "winxp", target_os = "wii", target_os = "wiiu")))]
        let module = {
            use $crate::__private::bwebgpu;
            include!(concat!(env!("OUT_DIR"), "/", $file, ".rs"))
        };
        #[cfg(any(target_vendor = "winxp", target_os = "wii", target_os = "wiiu"))]
        let module = ();
        $crate::Shader::compiled(module, $vertex, $fragment)
    }};
}

/// The format of a custom vertex attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VertexFormat {
    /// Two floats, `vec2<f32>`.
    Float32x2,
    /// Three floats, `vec3<f32>`.
    Float32x3,
    /// Four floats, `vec4<f32>`.
    Float32x4,
    /// Two unsigned integers, `vec2<u32>`.
    Uint32x2,
    /// Three unsigned integers, `vec3<u32>`.
    Uint32x3,
    /// Four bytes, `vec4<u32>`.
    Uint8x4,
    /// Four bytes from 0 to 1, `vec4<f32>`.
    Unorm8x4,
    /// Four signed shorts, `vec4<i32>`.
    Sint16x4,
}

impl VertexFormat {
    /// The size in bytes.
    pub const fn size(self) -> u32 {
        match self {
            Self::Uint8x4 | Self::Unorm8x4 => 4,
            Self::Float32x2 | Self::Uint32x2 | Self::Sint16x4 => 8,
            Self::Float32x3 | Self::Uint32x3 => 12,
            Self::Float32x4 => 16,
        }
    }
}

/// The attributes of custom vertex data, packed one after the other from location 0.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VertexLayout {
    /// The formats of locations 0, 1 and so on.
    pub attributes: Vec<VertexFormat>,
    /// Whether each element of the data is an instance, drawn as [`VertexLayout::vertices`]
    /// vertices that the shader makes from `vertex_index`, like the 6 corners of a quad.
    pub per_instance: bool,
    /// The vertices of one instance, when the data is per instance.
    pub vertices: u32,
}

impl VertexLayout {
    /// Data with one element per vertex.
    pub fn per_vertex(attributes: &[VertexFormat]) -> Self {
        Self {
            attributes: attributes.to_vec(),
            per_instance: false,
            vertices: 0,
        }
    }

    /// Data with one element per instance of a number of vertices.
    pub fn per_instance(attributes: &[VertexFormat], vertices: u32) -> Self {
        Self {
            attributes: attributes.to_vec(),
            per_instance: true,
            vertices,
        }
    }

    /// The bytes of one element.
    pub fn stride(&self) -> u32 {
        self.attributes.iter().map(|format| format.size()).sum()
    }
}

#[cfg_attr(
    not(webgpu),
    allow(dead_code, reason = "only webgpu draws custom shaders")
)]
pub(crate) struct StorageData {
    pub(crate) id: usize,
    pub(crate) version: u64,
    pub(crate) bytes: Vec<u8>,
}

/// Bytes a custom shader reads as storage, shared by the materials that use it. Writing it again
/// uploads it at the next frame.
#[derive(Clone)]
pub struct StorageBuffer(pub(crate) Rc<RefCell<StorageData>>);

impl StorageBuffer {
    /// A buffer with bytes, at least 16 are uploaded.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Rc::new(RefCell::new(StorageData {
            id: next_id(),
            version: 0,
            bytes,
        })))
    }

    /// Replaces the bytes.
    pub fn write(&self, bytes: Vec<u8>) {
        let mut data = self.0.borrow_mut();
        data.bytes = bytes;
        data.version += 1;
    }
}

impl PartialEq for StorageBuffer {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for StorageBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageBuffer")
            .field("bytes", &self.0.borrow().bytes.len())
            .finish()
    }
}

#[cfg_attr(
    not(webgpu),
    allow(dead_code, reason = "only webgpu draws custom shaders")
)]
pub(crate) struct TextureArrayAsset {
    pub(crate) id: usize,
    pub(crate) layers: Vec<Texture>,
}

/// Textures of the same size that a custom shader samples as layers of a `texture_2d_array`,
/// with the repeat and smoothing of the first.
#[derive(Clone)]
pub struct TextureArray(pub(crate) Rc<TextureArrayAsset>);

impl TextureArray {
    /// An array of layers.
    ///
    /// # Panics
    /// When there are no layers or they differ in size.
    pub fn new(layers: Vec<Texture>) -> Self {
        let first = layers.first().expect("A texture array has layers");
        assert!(
            layers
                .iter()
                .all(|layer| (layer.width(), layer.height()) == (first.width(), first.height())),
            "The layers of a texture array have the same size"
        );
        Self(Rc::new(TextureArrayAsset {
            id: next_id(),
            layers,
        }))
    }

    /// The number of layers.
    pub fn len(&self) -> usize {
        self.0.layers.len()
    }

    /// Whether it has no layers, never true.
    pub fn is_empty(&self) -> bool {
        self.0.layers.is_empty()
    }
}

impl PartialEq for TextureArray {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for TextureArray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextureArray")
            .field("layers", &self.0.layers.len())
            .finish()
    }
}

/// The custom shader of a material with its data.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomShader {
    /// The shader.
    pub shader: Shader,
    /// The bytes of the material's uniforms, after the engine block.
    pub uniforms: Vec<u8>,
    /// The storage the shader reads, if any.
    pub storage: Option<StorageBuffer>,
    /// The texture layers the shader samples instead of the material's texture, if any.
    pub layers: Option<TextureArray>,
}

impl CustomShader {
    /// A custom shader without uniforms, storage or layers.
    pub const fn new(shader: Shader) -> Self {
        Self {
            shader,
            uniforms: Vec::new(),
            storage: None,
            layers: None,
        }
    }

    /// With uniforms of floats, like `vec4<f32>` fields.
    pub fn with_uniforms(mut self, floats: &[f32]) -> Self {
        self.set_uniforms(floats);
        self
    }

    /// Replaces the uniforms with floats, like a time that changes every frame.
    pub fn set_uniforms(&mut self, floats: &[f32]) {
        self.uniforms = floats.iter().flat_map(|f| f.to_ne_bytes()).collect();
    }

    /// With uniforms of raw bytes, laid out like the WGSL struct.
    pub fn with_uniform_bytes(mut self, bytes: Vec<u8>) -> Self {
        self.uniforms = bytes;
        self
    }

    /// With storage.
    pub fn with_storage(mut self, storage: StorageBuffer) -> Self {
        self.storage = Some(storage);
        self
    }

    /// With texture layers.
    pub fn with_layers(mut self, layers: TextureArray) -> Self {
        self.layers = Some(layers);
        self
    }
}
