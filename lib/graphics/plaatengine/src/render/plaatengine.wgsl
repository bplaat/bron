/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The fixed function pipeline of plaatengine: vertex lighting with at most four lights, linear fog per pixel,
// vertex colors times a material color times a texture, and alpha cutout. Every draw reads its
// model matrix and material from the draws storage buffer with its instance index.

struct Light {
    // xyz: the direction towards the light or its position, w: 0 off, 1 directional, 2 point
    position: vec4<f32>,
    // rgb: the linear color times the intensity, w: the range of a point light
    color: vec4<f32>,
}

struct Environment {
    ambient: vec4<f32>,
    fog_color: vec4<f32>,
    // x: start, y: end, z: 1 when there is fog
    fog: vec4<f32>,
    camera: vec4<f32>,
    lights: array<Light, 4>,
}

struct Frame {
    // x: 1 when the surface needs gamma encoded colors
    settings: vec4<f32>,
    environments: array<Environment, 8>,
}

// The matrices are columns of vectors, the storage emulation of GL only reads vectors
struct Draw {
    model: array<vec4<f32>, 4>,
    view_projection: array<vec4<f32>, 4>,
    color: vec4<f32>,
    uv: vec4<f32>,
    // x: lit, y: cutout, z: fog, w: environment index
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var image: texture_2d<f32>;
@group(0) @binding(2) var image_sampler: sampler;
@group(0) @binding(3) var<storage, read> draws: array<Draw>;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    // rgb: the fog color, a: 1 when the draw is fogged
    @location(2) fog_color: vec4<f32>,
    // x: the distance to the camera, y: fog start, z: fog end
    @location(3) fog: vec3<f32>,
    @location(4) cutout: f32,
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3(0.0031308));
}

@vertex fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec4<i32>,
    @location(2) color: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @builtin(instance_index) instance: u32,
) -> Out {
    let draw = draws[instance];
    let environment = frame.environments[u32(draw.params.w)];
    let model = mat4x4(draw.model[0], draw.model[1], draw.model[2], draw.model[3]);
    let view_projection = mat4x4(
        draw.view_projection[0],
        draw.view_projection[1],
        draw.view_projection[2],
        draw.view_projection[3],
    );
    let world = model * vec4(position, 1.0);

    var out: Out;
    out.position = view_projection * world;
    out.color = vec4(to_linear(color.rgb), color.a) * draw.color;
    if draw.params.x > 0.5 {
        let n = normalize((model * vec4(vec3<f32>(normal.xyz) / 32767.0, 0.0)).xyz);
        var light = environment.ambient.rgb;
        for (var i = 0u; i < 4u; i++) {
            let l = environment.lights[i];
            if l.position.w == 1.0 {
                light += l.color.rgb * max(dot(n, l.position.xyz), 0.0);
            } else if l.position.w == 2.0 {
                let to_light = l.position.xyz - world.xyz;
                let distance = length(to_light);
                let fade = clamp(1.0 - distance / l.color.w, 0.0, 1.0);
                light += l.color.rgb * max(dot(n, to_light / max(distance, 0.0001)), 0.0) * fade * fade;
            }
        }
        out.color = vec4(out.color.rgb * light, out.color.a);
    }
    // The fog is found per pixel, so large triangles fade with the distance too
    let fogged = select(0.0, 1.0, draw.params.z > 0.5 && environment.fog.z > 0.5);
    out.fog_color = vec4(environment.fog_color.rgb, fogged);
    out.fog = vec3(length(world.xyz - environment.camera.xyz), environment.fog.x, environment.fog.y);
    out.uv = uv * draw.uv.xy + draw.uv.zw;
    out.cutout = draw.params.y;
    return out;
}

@fragment fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let color = in.color * textureSample(image, image_sampler, in.uv);
    if in.cutout > 0.5 && color.a < 0.5 {
        discard;
    }
    let fog = clamp((in.fog.x - in.fog.y) / max(in.fog.z - in.fog.y, 0.0001), 0.0, 1.0) * in.fog_color.a;
    var rgb = mix(color.rgb, in.fog_color.rgb, fog);
    if frame.settings.x > 0.5 {
        rgb = to_srgb(rgb);
    }
    return vec4(rgb, color.a);
}
