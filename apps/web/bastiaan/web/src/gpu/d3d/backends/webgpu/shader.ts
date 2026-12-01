/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The fixed function pipeline of pipeline.ts as one WGSL shader, and the shader of clears

import { E, ELEMENTS, F, P, T } from '../../pipeline.ts';
import { MCS, TA, TOP } from '../../state.ts';

export const SHADER = /* wgsl */ `
struct Light { diffuse: vec4f, specular: vec4f, ambient: vec4f, position: vec4f, direction: vec4f, atten: vec4f, spot: vec4f }
struct Uniforms {
    wvp: mat4x4f, worldView: mat4x4f, normalMat: mat4x4f, world: mat4x4f,
    texMat: array<mat4x4f, 8>,
    projection: mat4x4f,
    // The world matrices 1 to 3 of vertex blending, times the view, and their normal matrices
    worldViewBlend: array<mat4x4f, 3>, normalBlend: array<mat4x4f, 3>,
    matDiffuse: vec4f, matAmbient: vec4f, matSpecular: vec4f, matEmissive: vec4f,
    // power, alpha reference, fog start and end; render target size and the viewport's reciprocal size; fog density
    ambient: vec4f, misc: vec4f, viewport: vec4f, misc2: vec4f, fogColor: vec4f, tfactor: vec4f,
    // Point size, minimum and maximum; the scale factors A, B and C and the tween factor
    point: vec4f, pointScale: vec4f,
    lights: array<Light, 8>,
    clipPlanes: array<vec4f, 6>,
    // Per stage the bump matrix (00, 01, 10, 11), then luminance scale and offset
    bump: array<vec4f, 16>,
    lodBias: array<vec4f, 2>,
    // Per stream its first word and stride in bytes
    streams: array<vec4u, 8>,
    // Per element its stream, offset in bytes, D3DVSDT type and whether it is there
    elements: array<vec4u, ${ELEMENTS}>,
    // Flags; alpha function, vertex fog, table fog, light count, clip planes, stage count; material sources; light types
    controls: vec4u,
    // Blend weights; point flags; the first index of points
    controls2: vec4u,
    // Per stage: color op and args, alpha op and args (8 bits each), coordinates (set, texgen, count, projected),
    // texture bits (present, RGBA)
    stages: array<vec4u, 8>,
    // Per stage: color arg 0, alpha arg 0, result arg, cube map
    stages2: array<vec4u, 8>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> vb: array<u32>;
@group(0) @binding(2) var<storage, read> ib: array<u32>;

@group(1) @binding(0) var t0: texture_2d<f32>;
@group(1) @binding(1) var s0: sampler;
@group(1) @binding(2) var t1: texture_2d<f32>;
@group(1) @binding(3) var s1: sampler;
@group(1) @binding(4) var t2: texture_2d<f32>;
@group(1) @binding(5) var s2: sampler;
@group(1) @binding(6) var t3: texture_2d<f32>;
@group(1) @binding(7) var s3: sampler;
@group(1) @binding(8) var t4: texture_2d<f32>;
@group(1) @binding(9) var s4: sampler;
@group(1) @binding(10) var t5: texture_2d<f32>;
@group(1) @binding(11) var s5: sampler;
@group(1) @binding(12) var t6: texture_2d<f32>;
@group(1) @binding(13) var s6: sampler;
@group(1) @binding(14) var t7: texture_2d<f32>;
@group(1) @binding(15) var s7: sampler;
@group(1) @binding(16) var c0: texture_cube<f32>;
@group(1) @binding(17) var c1: texture_cube<f32>;
@group(1) @binding(18) var c2: texture_cube<f32>;
@group(1) @binding(19) var c3: texture_cube<f32>;

struct VOut {
    @builtin(position) position: vec4f,
    @location(0) diffuse: vec4f,
    @location(1) specular: vec4f,
    @location(2) @interpolate(flat) diffuseFlat: vec4f,
    @location(3) @interpolate(flat) specularFlat: vec4f,
    @location(4) tc0: vec4f, @location(5) tc1: vec4f, @location(6) tc2: vec4f, @location(7) tc3: vec4f,
    @location(8) tc4: vec4f, @location(9) tc5: vec4f, @location(10) tc6: vec4f, @location(11) tc7: vec4f,
    // Clip plane distances 0-3, then 4 and 5, the vertex fog factor and W
    @location(12) clip0: vec4f,
    @location(13) clip1: vec4f,
}

fn flag(bit: u32) -> bool { return (u.controls.x & bit) != 0u; }

fn has(reg: u32) -> bool { return u.elements[reg].w != 0u; }

fn halfword(byte: u32) -> f32 {
    let bits = (vb[byte >> 2u] >> ((byte & 2u) * 8u)) & 0xffffu;
    return f32(i32(bits << 16u) >> 16u);
}

// An element of a vertex, the missing components 0 and w 1 like Direct3D fills them
fn fetch(reg: u32, index: u32, fallback: vec4f) -> vec4f {
    let e = u.elements[reg];
    if (e.w == 0u) { return fallback; }
    let s = u.streams[e.x];
    let byte = s.x * 4u + index * s.y + e.y;
    let at = byte >> 2u;
    switch (e.z) {
        case 0u: { return vec4f(bitcast<f32>(vb[at]), 0.0, 0.0, 1.0); }
        case 1u: { return vec4f(bitcast<f32>(vb[at]), bitcast<f32>(vb[at + 1u]), 0.0, 1.0); }
        case 2u: { return vec4f(bitcast<f32>(vb[at]), bitcast<f32>(vb[at + 1u]), bitcast<f32>(vb[at + 2u]), 1.0); }
        case 3u: { return vec4f(bitcast<f32>(vb[at]), bitcast<f32>(vb[at + 1u]), bitcast<f32>(vb[at + 2u]), bitcast<f32>(vb[at + 3u])); }
        // D3DCOLOR is B, G, R, A in memory
        case 4u: { return unpack4x8unorm(vb[at]).zyxw; }
        case 5u: { return unpack4x8unorm(vb[at]) * 255.0; }
        case 6u: { return vec4f(halfword(byte), halfword(byte + 2u), 0.0, 1.0); }
        default: { return vec4f(halfword(byte), halfword(byte + 2u), halfword(byte + 4u), halfword(byte + 6u)); }
    }
}

fn fogFactor(mode: u32, depth: f32) -> f32 {
    switch (mode) {
        case 1u: { return clamp(exp(-u.misc2.x * depth), 0.0, 1.0); }
        case 2u: {
            let d = u.misc2.x * depth;
            return clamp(exp(-d * d), 0.0, 1.0);
        }
        case 3u: {
            let range = u.misc.w - u.misc.z;
            if (range == 0.0) { return 1.0; }
            return clamp((u.misc.w - depth) / range, 0.0, 1.0);
        }
        default: { return 1.0; }
    }
}

// A texture coordinate set as four components, padded like Direct3D pads them for the texture transform
fn texcoords(index: u32, which: u32) -> vec4f {
    let reg = 7u + min(which, 7u);
    let e = u.elements[reg];
    if (e.w == 0u) { return vec4f(0.0, 0.0, 1.0, 0.0); }
    var c = fetch(reg, index, vec4f(0.0));
    // The components of the D3DVSDT type, SHORT2 has two
    let size = select(select(e.z + 1u, 4u, e.z > 3u), 2u, e.z == ${T.SHORT2}u);
    if (size < 4u) { c[size] = 1.0; }
    for (var i = size + 1u; i < 4u; i++) { c[i] = 0.0; }
    return c;
}

fn material(source: u32, fallback: vec4f, c1: vec4f, c2: vec4f) -> vec4f {
    if (source == ${MCS.COLOR1}u) { return c1; }
    if (source == ${MCS.COLOR2}u) { return c2; }
    return fallback;
}

@vertex fn vs(@builtin(vertex_index) vertexIndex: u32) -> VOut {
    var o: VOut;
    let points = u.controls2.y;
    let isPoint = (points & ${P.POINTS}u) != 0u;
    let index = select(vertexIndex, ib[u.controls2.z + vertexIndex / 6u], isPoint);
    let vd = fetch(${E.DIFFUSE}u, index, vec4f(1.0));
    let vsp = fetch(${E.SPECULAR}u, index, vec4f(0.0));
    var tcs = array<vec4f, 8>();
    var fog = vsp.a;
    var size = select(u.point.x, fetch(${E.PSIZE}u, index, vec4f(1.0)).x, has(${E.PSIZE}u));
    if (flag(${F.TRANSFORMED}u)) {
        let pos = fetch(${E.POSITION}u, index, vec4f(0.0, 0.0, 0.0, 1.0));
        let w = select(1.0, 1.0 / pos.w, pos.w > 0.0 && pos.w < 1e30);
        // Direct3D's pixel centers are on whole coordinates, WebGPU's half a pixel further
        let ndc = vec2f((pos.x + 0.5) / u.viewport.x * 2.0 - 1.0, 1.0 - (pos.y + 0.5) / u.viewport.y * 2.0);
        o.position = vec4f(ndc * w, pos.z * w, w);
        o.diffuse = vd;
        o.specular = vsp;
        for (var i = 0u; i < 8u; i++) { tcs[i] = texcoords(index, u.stages[i].z & 0xffu); }
        o.clip0 = vec4f(1.0);
        o.clip1 = vec4f(1.0, 1.0, fog, w);
    } else {
        var p = fetch(${E.POSITION}u, index, vec4f(0.0, 0.0, 0.0, 1.0)).xyz;
        var normal = fetch(${E.NORMAL}u, index, vec4f(0.0)).xyz;
        if (flag(${F.TWEEN}u)) {
            p = mix(p, fetch(${E.POSITION2}u, index, vec4f(p, 1.0)).xyz, u.pointScale.w);
            normal = mix(normal, fetch(${E.NORMAL2}u, index, vec4f(normal, 0.0)).xyz, u.pointScale.w);
        }
        let p4 = vec4f(p, 1.0);
        var eye: vec3f;
        var n: vec3f;
        var clip: vec4f;
        let blend = u.controls2.x;
        if (blend == 0u) {
            eye = (u.worldView * p4).xyz;
            n = (u.normalMat * vec4f(normal, 0.0)).xyz;
            clip = u.wvp * p4;
        } else {
            // The weights of the first matrices from the vertex, the last one what remains
            let weights = fetch(${E.BLENDWEIGHT}u, index, vec4f(0.0));
            var rest = 1.0;
            eye = vec3f(0.0);
            n = vec3f(0.0);
            for (var i = 0u; i <= blend; i++) {
                var weight = rest;
                if (i < blend) {
                    weight = weights[i];
                    rest -= weight;
                }
                if (i == 0u) {
                    eye += weight * (u.worldView * p4).xyz;
                    n += weight * (u.normalMat * vec4f(normal, 0.0)).xyz;
                } else {
                    eye += weight * (u.worldViewBlend[i - 1u] * p4).xyz;
                    n += weight * (u.normalBlend[i - 1u] * vec4f(normal, 0.0)).xyz;
                }
            }
            clip = u.projection * vec4f(eye, 1.0);
        }
        clip.x += clip.w * u.viewport.z;
        clip.y -= clip.w * u.viewport.w;
        o.position = clip;
        if (flag(${F.NORMALIZE}u)) { n = normalize(n); }
        let toViewer = select(vec3f(0.0, 0.0, -1.0), normalize(-eye), flag(${F.LOCAL_VIEWER}u));
        if (flag(${F.LIGHTING}u)) {
            let sources = u.controls.z;
            let md = material(sources & 3u, u.matDiffuse, vd, vsp);
            let ms = material((sources >> 2u) & 3u, u.matSpecular, vd, vsp);
            let ma = material((sources >> 4u) & 3u, u.matAmbient, vd, vsp);
            let me = material((sources >> 6u) & 3u, u.matEmissive, vd, vsp);
            var dsum = vec3f(0.0);
            var ssum = vec3f(0.0);
            var asum = vec3f(0.0);
            let lights = (u.controls.y >> 12u) & 15u;
            for (var i = 0u; i < lights; i++) {
                let l = u.lights[i];
                let kind = (u.controls.w >> (2u * i)) & 3u;
                var ld: vec3f;
                var att = 1.0;
                if (kind == 3u) {
                    ld = normalize(-l.direction.xyz);
                } else {
                    let d = l.position.xyz - eye;
                    let dist = length(d);
                    ld = d / max(dist, 1e-6);
                    let denominator = l.atten.x + l.atten.y * dist + l.atten.z * dist * dist;
                    att = select(0.0, 1.0 / max(denominator, 1e-6), dist <= l.position.w);
                    if (kind == 2u) {
                        let rho = dot(-ld, normalize(l.direction.xyz));
                        let cone = pow(clamp((rho - l.spot.y) / max(l.spot.x - l.spot.y, 1e-6), 0.0, 1.0), max(l.direction.w, 1e-6));
                        att *= select(select(cone, 0.0, rho <= l.spot.y), 1.0, rho > l.spot.x);
                    }
                }
                asum += l.ambient.rgb * att;
                let ndl = dot(n, ld);
                if (ndl > 0.0) {
                    dsum += l.diffuse.rgb * ndl * att;
                    if (flag(${F.SPECULAR_LIGHTING}u)) {
                        let h = normalize(ld + toViewer);
                        ssum += l.specular.rgb * pow(max(dot(n, h), 0.0), max(u.misc.x, 1e-6)) * att;
                    }
                }
            }
            o.diffuse = clamp(vec4f(me.rgb + ma.rgb * (u.ambient.rgb + asum) + md.rgb * dsum, md.a), vec4f(0.0), vec4f(1.0));
            o.specular = clamp(vec4f(ms.rgb * ssum, ms.a), vec4f(0.0), vec4f(1.0));
        } else {
            o.diffuse = vd;
            o.specular = vsp;
        }
        let vertexFog = (u.controls.y >> 4u) & 15u;
        if (vertexFog != 0u) { fog = fogFactor(vertexFog, select(eye.z, length(eye), flag(${F.RANGE_FOG}u))); }
        for (var i = 0u; i < 8u; i++) {
            let tcFlags = u.stages[i].z;
            var c: vec4f;
            switch ((tcFlags >> 8u) & 0xffu) {
                case 1u: { c = vec4f(n, 1.0); }
                case 2u: { c = vec4f(eye, 1.0); }
                case 3u: { c = vec4f(reflect(select(vec3f(0.0, 0.0, 1.0), normalize(eye), flag(${F.LOCAL_VIEWER}u)), n), 1.0); }
                default: { c = texcoords(index, tcFlags & 0xffu); }
            }
            if (((tcFlags >> 16u) & 0xffu) != 0u) { c = u.texMat[i] * c; }
            tcs[i] = c;
        }
        let wp = vec4f((u.world * p4).xyz, 1.0);
        let planes = (u.controls.y >> 16u) & 0x3fu;
        var d = array<f32, 6>();
        for (var i = 0u; i < 6u; i++) { d[i] = select(1.0, dot(u.clipPlanes[i], wp), (planes & (1u << i)) != 0u); }
        o.clip0 = vec4f(d[0], d[1], d[2], d[3]);
        o.clip1 = vec4f(d[4], d[5], fog, clip.w);
        // Points shrink with the distance by the scale factors
        if ((points & ${P.SCALE}u) != 0u) {
            let distance = length(eye);
            size = size / u.viewport.w * sqrt(1.0 / max(u.pointScale.x + u.pointScale.y * distance + u.pointScale.z * distance * distance, 1e-6));
        }
    }
    if (isPoint) {
        // A quad of the point's size in pixels around it, two triangles clockwise on the screen
        var corners = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
        let corner = corners[vertexIndex % 6u];
        let half = clamp(size, u.point.y, u.point.z) * 0.5;
        // Pretransformed vertices span the render target, the others the viewport
        let pixel = select(2.0 * u.viewport.zw, 2.0 / u.viewport.xy, flag(${F.TRANSFORMED}u));
        o.position = vec4f(o.position.xy + corner * vec2f(half, -half) * pixel * o.position.w, o.position.zw);
        if ((points & ${P.SPRITE}u) != 0u) {
            for (var i = 0u; i < 8u; i++) { tcs[i] = vec4f(corner * 0.5 + 0.5, 0.0, 1.0); }
        }
    }
    o.diffuseFlat = o.diffuse;
    o.specularFlat = o.specular;
    o.tc0 = tcs[0]; o.tc1 = tcs[1]; o.tc2 = tcs[2]; o.tc3 = tcs[3];
    o.tc4 = tcs[4]; o.tc5 = tcs[5]; o.tc6 = tcs[6]; o.tc7 = tcs[7];
    return o;
}

fn argument(code: u32, diffuse: vec4f, current: vec4f, texel: vec4f, specular: vec4f, temp: vec4f) -> vec4f {
    var value: vec4f;
    switch (code & 0xfu) {
        case ${TA.DIFFUSE}u: { value = diffuse; }
        case ${TA.TEXTURE}u: { value = texel; }
        case ${TA.TFACTOR}u: { value = u.tfactor; }
        case ${TA.SPECULAR}u: { value = specular; }
        case ${TA.TEMP}u: { value = temp; }
        default: { value = current; }
    }
    if ((code & ${TA.ALPHAREPLICATE}u) != 0u) { value = vec4f(value.a); }
    if ((code & ${TA.COMPLEMENT}u) != 0u) { value = vec4f(1.0) - value; }
    return value;
}

fn operation(op: u32, a0: vec4f, a: vec4f, b: vec4f, diffuse: vec4f, texel: vec4f, current: vec4f) -> vec4f {
    switch (op) {
        case ${TOP.SELECTARG1}u, ${TOP.PREMODULATE}u: { return a; }
        case ${TOP.SELECTARG2}u: { return b; }
        case ${TOP.MODULATE}u: { return a * b; }
        case ${TOP.MODULATE2X}u: { return a * b * 2.0; }
        case ${TOP.MODULATE4X}u: { return a * b * 4.0; }
        case ${TOP.ADD}u: { return a + b; }
        case ${TOP.ADDSIGNED}u: { return a + b - vec4f(0.5); }
        case ${TOP.ADDSIGNED2X}u: { return (a + b - vec4f(0.5)) * 2.0; }
        case ${TOP.SUBTRACT}u: { return a - b; }
        case ${TOP.ADDSMOOTH}u: { return a + b - a * b; }
        case ${TOP.BLENDDIFFUSEALPHA}u: { return mix(b, a, diffuse.a); }
        case ${TOP.BLENDTEXTUREALPHA}u: { return mix(b, a, texel.a); }
        case ${TOP.BLENDFACTORALPHA}u: { return mix(b, a, u.tfactor.a); }
        case ${TOP.BLENDTEXTUREALPHAPM}u: { return a + b * (1.0 - texel.a); }
        case ${TOP.BLENDCURRENTALPHA}u: { return mix(b, a, current.a); }
        case ${TOP.MODULATEALPHA_ADDCOLOR}u: { return a + vec4f(a.a) * b; }
        case ${TOP.MODULATECOLOR_ADDALPHA}u: { return a * b + vec4f(a.a); }
        case ${TOP.MODULATEINVALPHA_ADDCOLOR}u: { return vec4f(1.0 - a.a) * b + a; }
        case ${TOP.MODULATEINVCOLOR_ADDALPHA}u: { return (vec4f(1.0) - a) * b + vec4f(a.a); }
        case ${TOP.DOTPRODUCT3}u: { return vec4f(clamp(4.0 * dot(a.rgb - vec3f(0.5), b.rgb - vec3f(0.5)), 0.0, 1.0)); }
        case ${TOP.MULTIPLYADD}u: { return a0 + a * b; }
        case ${TOP.LERP}u: { return a0 * a + (vec4f(1.0) - a0) * b; }
        default: { return current; }
    }
}

fn isBump(op: u32) -> bool { return op == ${TOP.BUMPENVMAP}u || op == ${TOP.BUMPENVMAPLUMINANCE}u; }

// The coordinates of a stage, projected, and offset by the bump map of the stage before
fn coords(i: u32, tc: vec4f, previous: vec4f) -> vec2f {
    let c = u.stages[i].z;
    let count = (c >> 16u) & 0xffu;
    var uv = tc.xy;
    if ((c >> 24u) != 0u && count > 1u) { uv = uv / tc[count - 1u]; }
    if (i > 0u && isBump(u.stages[i - 1u].x & 0xffu)) {
        let m = u.bump[2u * (i - 1u)];
        uv += vec2f(m.x * previous.x + m.z * previous.y, m.y * previous.x + m.w * previous.y);
    }
    return uv;
}

fn compare(func: u32, a: f32, r: f32) -> bool {
    switch (func) {
        case 1u: { return false; }
        case 2u: { return a < r; }
        case 3u: { return a == r; }
        case 4u: { return a <= r; }
        case 5u: { return a > r; }
        case 6u: { return a != r; }
        case 7u: { return a >= r; }
        default: { return true; }
    }
}

fn sampled(i: u32, count: u32) -> bool { return count > i && (u.stages[i].w & 1u) != 0u; }
fn cube(i: u32) -> bool { return u.stages2[i].w != 0u; }

@fragment fn fs(in: VOut) -> @location(0) vec4f {
    let count = (u.controls.y >> 24u) & 15u;
    let white = vec4f(1.0);
    // The samples, in uniform control flow: branches only depend on uniforms
    var tex = array<vec4f, 8>(white, white, white, white, white, white, white, white);
    let bias = array<f32, 8>(u.lodBias[0].x, u.lodBias[0].y, u.lodBias[0].z, u.lodBias[0].w,
        u.lodBias[1].x, u.lodBias[1].y, u.lodBias[1].z, u.lodBias[1].w);
    if (sampled(0u, count)) {
        if (cube(0u)) { tex[0] = textureSampleBias(c0, s0, in.tc0.xyz, bias[0]); }
        else { tex[0] = textureSampleBias(t0, s0, coords(0u, in.tc0, white), bias[0]); }
    }
    if (sampled(1u, count)) {
        if (cube(1u)) { tex[1] = textureSampleBias(c1, s1, in.tc1.xyz, bias[1]); }
        else { tex[1] = textureSampleBias(t1, s1, coords(1u, in.tc1, tex[0]), bias[1]); }
    }
    if (sampled(2u, count)) {
        if (cube(2u)) { tex[2] = textureSampleBias(c2, s2, in.tc2.xyz, bias[2]); }
        else { tex[2] = textureSampleBias(t2, s2, coords(2u, in.tc2, tex[1]), bias[2]); }
    }
    if (sampled(3u, count)) {
        if (cube(3u)) { tex[3] = textureSampleBias(c3, s3, in.tc3.xyz, bias[3]); }
        else { tex[3] = textureSampleBias(t3, s3, coords(3u, in.tc3, tex[2]), bias[3]); }
    }
    if (sampled(4u, count)) { tex[4] = textureSampleBias(t4, s4, coords(4u, in.tc4, tex[3]), bias[4]); }
    if (sampled(5u, count)) { tex[5] = textureSampleBias(t5, s5, coords(5u, in.tc5, tex[4]), bias[5]); }
    if (sampled(6u, count)) { tex[6] = textureSampleBias(t6, s6, coords(6u, in.tc6, tex[5]), bias[6]); }
    if (sampled(7u, count)) { tex[7] = textureSampleBias(t7, s7, coords(7u, in.tc7, tex[6]), bias[7]); }

    let isFlat = flag(${F.FLAT}u);
    let diffuse = select(in.diffuse, in.diffuseFlat, isFlat);
    let specular = select(in.specular, in.specularFlat, isFlat);
    var current = diffuse;
    var temp = vec4f(0.0);
    for (var i = 0u; i < count; i++) {
        let s = u.stages[i];
        let s2 = u.stages2[i];
        let colorOp = s.x & 0xffu;
        if (isBump(colorOp)) { continue; }
        var texel = tex[i];
        if ((s.w & 4u) != 0u) { texel.a = 1.0; }
        // BUMPENVMAPLUMINANCE scales the next texel by L times the scale plus the offset, V8U8 maps have an L of 1
        if (i > 0u && (u.stages[i - 1u].x & 0xffu) == ${TOP.BUMPENVMAPLUMINANCE}u) {
            let l = u.bump[2u * (i - 1u) + 1u];
            texel = vec4f(texel.rgb * clamp(l.x + l.y, 0.0, 1.0), texel.a);
        }
        let c = operation(colorOp, argument(s2.x, diffuse, current, texel, specular, temp),
            argument((s.x >> 8u) & 0xffu, diffuse, current, texel, specular, temp),
            argument((s.x >> 16u) & 0xffu, diffuse, current, texel, specular, temp), diffuse, texel, current);
        let a = operation(s.y & 0xffu, argument(s2.y, diffuse, current, texel, specular, temp),
            argument((s.y >> 8u) & 0xffu, diffuse, current, texel, specular, temp),
            argument((s.y >> 16u) & 0xffu, diffuse, current, texel, specular, temp), diffuse, texel, current);
        // DOTPRODUCT3 goes into the alpha too
        let result = clamp(select(vec4f(c.rgb, a.a), c, colorOp == ${TOP.DOTPRODUCT3}u), vec4f(0.0), vec4f(1.0));
        // D3DTSS_RESULTARG: the stage's result in the current or the temporary reg
        if (s2.z == ${TA.TEMP}u) { temp = result; } else { current = result; }
    }
    if (flag(${F.SPECULAR_ADD}u)) { current = vec4f(min(current.rgb + specular.rgb, vec3f(1.0)), current.a); }
    if (flag(${F.FOG}u)) {
        let table = (u.controls.y >> 8u) & 15u;
        var f = in.clip1.z;
        if (table != 0u) { f = fogFactor(table, select(in.position.z, in.clip1.w, flag(${F.FOG_W}u))); }
        current = vec4f(mix(u.fogColor.rgb, current.rgb, f), current.a);
    }
    if (!compare(u.controls.y & 15u, round(current.a * 255.0), u.misc.y)) { discard; }
    if (flag(${F.COLOR_KEY}u) && tex[0].a < 0.5) { discard; }
    if (any(in.clip0 < vec4f(0.0)) || any(in.clip1.xy < vec2f(0.0))) { discard; }
    return current;
}
`;

export const CLEAR_SHADER = /* wgsl */ `
struct Clear { color: vec4f, depth: vec4f }
@group(0) @binding(0) var<uniform> c: Clear;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let xy = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4f(xy, c.depth.x, 1.0);
}
@fragment fn fs() -> @location(0) vec4f { return c.color; }
`;
