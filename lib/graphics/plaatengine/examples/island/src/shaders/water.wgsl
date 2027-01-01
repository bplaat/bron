/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The sea of the island: waves of sines light it per pixel, the water texture scrolls over it
// twice, and it reflects the sky more at grazing angles with a glint of the sun.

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
    // x: the time in seconds
    water: vec4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var ripples: texture_2d<f32>;
@group(0) @binding(2) var ripple_sampler: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3(0.0031308));
}

@vertex fn vs_water(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec4<i32>,
    @location(2) color: vec4<f32>,
    @location(3) uv: vec2<f32>,
) -> Out {
    let world = uniforms.engine.model * vec4(position, 1.0);
    var out: Out;
    out.position = uniforms.engine.view_projection * world;
    out.world = world.xyz;
    return out;
}

// The normal of four waves, each a direction, frequency and speed, with their derivatives
fn wave_normal(p: vec2<f32>, t: f32) -> vec3<f32> {
    let waves = array(
        vec4(0.8, 0.6, 0.35, 0.9),
        vec4(-0.5, 0.86, 0.7, 1.3),
        vec4(0.2, -0.98, 1.6, 1.9),
        vec4(-0.9, -0.44, 3.1, 2.6),
    );
    var slope = vec2(0.0);
    for (var i = 0u; i < 4u; i++) {
        let wave = waves[i];
        let phase = dot(wave.xy, p) * wave.z + t * wave.w;
        slope += wave.xy * cos(phase) * 0.06;
    }
    return normalize(vec3(-slope.x, 1.0, -slope.y));
}

@fragment fn fs_water(in: Out) -> @location(0) vec4<f32> {
    let engine = uniforms.engine;
    let t = uniforms.water.x;
    let n = wave_normal(in.world.xz, t);
    let view = normalize(engine.camera.xyz - in.world);

    // Two layers of ripples that drift apart
    let a = textureSample(ripples, ripple_sampler, in.world.xz * 0.2 + vec2(t * 0.02, t * 0.01));
    let b = textureSample(ripples, ripple_sampler, in.world.xz * 0.13 - vec2(t * 0.015, -t * 0.02));
    let ripple = dot(a.rgb + b.rgb, vec3(0.5 / 3.0));

    let sun = engine.sun_direction.xyz;
    let lit = engine.ambient.rgb + engine.sun_color.rgb * max(dot(n, sun), 0.0) * engine.sun_direction.w;
    let water = vec3(0.03, 0.27, 0.36) * (0.55 + 0.9 * ripple) * lit;
    let sky = select(vec3(0.55, 0.74, 0.9), engine.fog_color.rgb, engine.fog_color.a > 0.5);
    let fresnel = 0.02 + 0.98 * pow(1.0 - max(dot(n, view), 0.0), 5.0);
    var color = mix(water, sky, fresnel);
    let half_way = normalize(sun + view);
    color += engine.sun_color.rgb * pow(max(dot(n, half_way), 0.0), 240.0) * 3.0 * engine.sun_direction.w;

    let distance = length(engine.camera.xyz - in.world);
    let fog = clamp((distance - engine.fog.x) / max(engine.fog.y - engine.fog.x, 0.0001), 0.0, 1.0);
    color = mix(color, engine.fog_color.rgb, fog * engine.fog_color.a);
    if engine.settings.x > 0.5 {
        color = to_srgb(color);
    }
    return vec4(color, mix(engine.color.a, 1.0, fresnel));
}
