/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The fixed function pipeline of pipeline.ts as one WGSL shader, and the shader of clears

import { E, ELEMENTS, F, P, T } from '../../pipeline.ts';
import { MCS, STAGES, TA, TOP } from '../../state.ts';
import type { ColorKey } from '../backend.ts';

const varyings = (clips: boolean) => /* wgsl */ `
    @builtin(position) position: vec4f,
    @location(0) diffuse: vec4f,
    @location(1) specular: vec4f,
    @location(2) @interpolate(flat) diffuseFlat: vec4f,
    @location(3) @interpolate(flat) specularFlat: vec4f,
    @location(4) tc0: vec4f, @location(5) tc1: vec4f, @location(6) tc2: vec4f, @location(7) tc3: vec4f,
    @location(8) tc4: vec4f, @location(9) tc5: vec4f, @location(10) tc6: vec4f, @location(11) tc7: vec4f,
    ${clips ? '' : '@location(12) clip0: vec4f,'}
    @location(13) clip1: vec4f,
`;

export const shader = (key: ColorKey, clips: boolean) => /* wgsl */ `
${clips ? 'enable clip_distances;' : ''}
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

${Array.from(
    { length: STAGES },
    (_, i) =>
        `@group(1) @binding(${i * 2}) var t${i}: texture_${i === 0 && key === 'cube' ? 'cube' : '2d'}<f32>;
@group(1) @binding(${i * 2 + 1}) var s${i}: sampler;
@group(1) @binding(${STAGES * 2 + i}) var c${i}: texture_${i === 0 && key === '2d' ? '2d' : 'cube'}<f32>;`,
).join('\n')}

struct VOut { ${varyings(clips)} ${clips ? '@builtin(clip_distances) distances: array<f32, 6>,' : ''} }
${clips ? `struct FragmentInput { ${varyings(true)} }` : ''}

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

struct VertexGeometry {
    position: vec4f,
    eye: vec3f,
    normal: vec3f,
    clip: vec4f,
}

fn vertexGeometry(index: u32) -> VertexGeometry {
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
    if (flag(${F.NORMALIZE}u)) { n = normalize(n); }
    return VertexGeometry(p4, eye, n, clip);
}

fn stageCoords(stage: u32, flags: u32, index: u32, eye: vec3f, n: vec3f) -> vec4f {
    var c: vec4f;
    switch ((flags >> 8u) & 0xffu) {
        case 1u: { c = vec4f(n, 1.0); }
        case 2u: { c = vec4f(eye, 1.0); }
        case 3u: { c = vec4f(reflect(select(vec3f(0.0, 0.0, 1.0), normalize(eye), flag(${F.LOCAL_VIEWER}u)), n), 1.0); }
        default: { c = texcoords(index, flags & 0xffu); }
    }
    if (!flag(${F.TRANSFORMED}u) && ((flags >> 16u) & 0xffu) != 0u) { c = u.texMat[stage] * c; }
    return c;
}

// Cut the coordinate circle at its largest gap so the primitive interpolates over the shortest arc.
fn wrapCoord(a: f32, b: f32, c: f32) -> f32 {
    let lo = min(a, min(b, c));
    let hi = max(a, max(b, c));
    let mid = max(min(a, b), min(max(a, b), c));
    let seam = 1.0 - (hi - lo);
    let lower = mid - lo;
    let upper = hi - mid;
    if (lower > seam && lower >= upper) { return select(a, a + 1.0, a < mid); }
    if (upper > seam && upper > lower) { return select(a, a + 1.0, a < hi); }
    return a;
}

@vertex fn vs(@builtin(vertex_index) vertexIndex: u32) -> VOut {
    var o: VOut;
    let points = u.controls2.y;
    let isPoint = (points & ${P.POINTS}u) != 0u;
    let primitiveSize = u.controls2.w;
    var index = vertexIndex;
    if (isPoint) { index = ib[u.controls2.z + vertexIndex / 6u]; }
    if (primitiveSize != 0u) { index = ib[u.controls2.z + vertexIndex]; }
    let vd = fetch(${E.DIFFUSE}u, index, vec4f(1.0));
    let vsp = fetch(${E.SPECULAR}u, index, vec4f(0.0));
    var tcs = array<vec4f, 8>();
    var eye = vec3f(0.0);
    var n = vec3f(0.0);
    var fog = vsp.a;
    var size = select(u.point.x, fetch(${E.PSIZE}u, index, vec4f(1.0)).x, has(${E.PSIZE}u));
    // The geometry of the vertex, then of the other vertices of a wrapped primitive, from one call the compiler
    // doesn't have to inline three times
    var vertices = array<u32, 3>(index, index, index);
    if (primitiveSize != 0u) {
        let corner = vertexIndex % primitiveSize;
        let first = u.controls2.z + vertexIndex - corner;
        vertices[1] = ib[first + (corner + 1u) % primitiveSize];
        vertices[2] = ib[first + (corner + 2u) % primitiveSize];
    }
    var geometry = array<VertexGeometry, 3>();
    let computed = select(select(1u, 3u, primitiveSize != 0u), 0u, flag(${F.TRANSFORMED}u));
    for (var k = 0u; k < computed; k++) { geometry[k] = vertexGeometry(vertices[k]); }
    if (flag(${F.TRANSFORMED}u)) {
        let pos = fetch(${E.POSITION}u, index, vec4f(0.0, 0.0, 0.0, 1.0));
        let w = select(1.0, 1.0 / pos.w, pos.w > 0.0 && pos.w < 1e30);
        // Direct3D's pixel centers are on whole coordinates, WebGPU's half a pixel further
        let ndc = vec2f((pos.x + 0.5) / u.viewport.x * 2.0 - 1.0, 1.0 - (pos.y + 0.5) / u.viewport.y * 2.0);
        o.position = vec4f(ndc * w, pos.z * w, w);
        o.diffuse = vd;
        o.specular = vsp;
        ${clips ? 'o.distances = array<f32, 6>(1, 1, 1, 1, 1, 1);' : 'o.clip0 = vec4f(1.0);'}
        o.clip1 = vec4f(1.0, 1.0, fog, w);
    } else {
        let p4 = geometry[0].position;
        eye = geometry[0].eye;
        n = geometry[0].normal;
        var clip = geometry[0].clip;
        clip.x += clip.w * u.viewport.z;
        clip.y -= clip.w * u.viewport.w;
        o.position = clip;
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
        let wp = vec4f((u.world * p4).xyz, 1.0);
        let planes = (u.controls.y >> 16u) & 0x3fu;
        var d = array<f32, 6>();
        for (var i = 0u; i < 6u; i++) { d[i] = select(1.0, dot(u.clipPlanes[i], wp), (planes & (1u << i)) != 0u); }
        ${clips ? 'o.distances = d;' : 'o.clip0 = vec4f(d[0], d[1], d[2], d[3]);'}
        o.clip1 = vec4f(d[4], d[5], fog, clip.w);
        // Points shrink with the distance by the scale factors
        if ((points & ${P.SCALE}u) != 0u) {
            let distance = length(eye);
            size = size / u.viewport.w * sqrt(1.0 / max(u.pointScale.x + u.pointScale.y * distance + u.pointScale.z * distance * distance, 1e-6));
        }
    }
    let stageCount = (u.controls.y >> 24u) & 15u;
    for (var i = 0u; i < stageCount; i++) {
        let flags = u.stages[i].z;
        var c = stageCoords(i, flags, index, eye, n);
        let mask = u.stages[i].w >> 4u;
        if (primitiveSize != 0u && mask != 0u) {
            let b = stageCoords(i, flags, vertices[1], geometry[1].eye, geometry[1].normal);
            let d = stageCoords(i, flags, vertices[2], geometry[2].eye, geometry[2].normal);
            for (var axis = 0u; axis < 4u; axis++) {
                if ((mask & (1u << axis)) != 0u) { c[axis] = wrapCoord(c[axis], b[axis], d[axis]); }
            }
        }
        tcs[i] = c;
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

@fragment fn fs(in: ${clips ? 'FragmentInput' : 'VOut'}) -> @location(0) vec4f {
    let count = (u.controls.y >> 24u) & 15u;
    let white = vec4f(1.0);
    // The samples, in uniform control flow: branches only depend on uniforms
    var tex = array<vec4f, 8>(white, white, white, white, white, white, white, white);
    ${key ? 'var keyMask = 1.0;' : ''}
    let bias = array<f32, 8>(u.lodBias[0].x, u.lodBias[0].y, u.lodBias[0].z, u.lodBias[0].w,
        u.lodBias[1].x, u.lodBias[1].y, u.lodBias[1].z, u.lodBias[1].w);
${Array.from({ length: STAGES }, (_, i) => {
    const previous = i === 0 ? 'white' : `tex[${i - 1}]`;
    const sample = (cube: boolean, texture = cube ? `c${i}` : `t${i}`) =>
        `textureSampleBias(${texture}, s${i}, ${cube ? `in.tc${i}.xyz` : `coords(${i}u, in.tc${i}, ${previous})`}, bias[${i}])`;
    const normal = `if (cube(${i}u)) { tex[${i}] = ${sample(true)}; }
        else { tex[${i}] = ${sample(false)}; }`;
    const cube = key === 'cube';
    return `    if (sampled(${i}u, count)) {
        ${
            i === 0 && key
                ? `tex[0] = ${sample(cube)};
        keyMask = ${sample(cube, cube ? 't0' : 'c0')}.a;`
                : normal
        }
    }`;
}).join('\n')}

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
    ${clips ? '' : 'if (any(in.clip0 < vec4f(0.0)) || any(in.clip1.xy < vec2f(0.0))) { discard; }'}
    ${key ? 'if (keyMask < 0.5) { discard; }' : ''}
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
