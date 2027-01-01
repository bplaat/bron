/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The custom shader of the renderer tests: a mesh in the color of its uniforms, and quads made
// from per instance data that sample a texture array layer at an offset from the storage.

struct Engine {
    model: mat4x4<f32>,
    view_projection: mat4x4<f32>,
    camera: vec4<f32>,
    ambient: vec4<f32>,
    sun_direction: vec4<f32>,
    sun_color: vec4<f32>,
    fog_color: vec4<f32>,
    fog: vec4<f32>,
    color: vec4<f32>,
    settings: vec4<f32>,
}

struct Uniforms {
    engine: Engine,
    tint: vec4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var layers: texture_2d_array<f32>;
@group(0) @binding(2) var layer_sampler: sampler;
@group(0) @binding(3) var<storage, read> offsets: array<vec4<f32>>;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: i32,
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3(0.0031308));
}

fn encode(color: vec4<f32>) -> vec4<f32> {
    if uniforms.engine.settings.x > 0.5 {
        return vec4(to_srgb(color.rgb), color.a);
    }
    return color;
}

@vertex fn vs_mesh(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec4<i32>,
    @location(2) color: vec4<f32>,
    @location(3) uv: vec2<f32>,
) -> Out {
    var out: Out;
    out.position = uniforms.engine.view_projection * uniforms.engine.model * vec4(position, 1.0);
    out.uv = uv;
    out.layer = 0;
    return out;
}

@fragment fn fs_mesh(in: Out) -> @location(0) vec4<f32> {
    return encode(uniforms.tint);
}

@vertex fn vs_quad(@builtin(vertex_index) index: u32, @location(0) packed: vec2<u32>) -> Out {
    let corners = array(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
        vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0),
    );
    let corner = corners[index];
    let world = offsets[packed.y].xyz + vec3(corner.x, 0.0, -corner.y);
    var out: Out;
    out.position = uniforms.engine.view_projection * vec4(world, 1.0);
    out.uv = corner;
    out.layer = i32(packed.x);
    return out;
}

@fragment fn fs_quad(in: Out) -> @location(0) vec4<f32> {
    return encode(textureSample(layers, layer_sampler, in.uv, in.layer));
}
