/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The WGSL shader of the WebGPU backend in GLSL ES 3.0 for WebGL2, which reads the same uniforms as a std140 block. WebGL2
// has no storage buffers: the vertex and index words come from data textures. Textures keep BGRA in their RGBA
// channels, so the shader swaps what it samples, unless the stage's texture samples as RGBA, and what it writes.
// Positions end up flipped in Y, so rows of the render target are the rows of Direct3D, and with GL's depth of -W to W.

import { E, ELEMENTS, F, P, T } from '../../pipeline.ts';
import { MCS, STAGES, TA, TOP } from '../../state.ts';
import type { ColorKey } from '../backend.ts';

// The width of the data textures, their words go row by row
export const DATA_WIDTH = 2048;

const common = (clips: boolean) => /* glsl */ `#version 300 es
${clips ? '#extension GL_ANGLE_clip_cull_distance : require' : ''}
precision highp float;
precision highp int;
precision highp sampler2D;
precision highp samplerCube;
precision highp usampler2D;

struct Light { vec4 diffuse; vec4 specular; vec4 ambient; vec4 position; vec4 direction; vec4 atten; vec4 spot; };
layout(std140) uniform Uniforms {
    mat4 wvp; mat4 worldView; mat4 normalMat; mat4 world;
    mat4 texMat[8];
    mat4 projection;
    mat4 worldViewBlend[3]; mat4 normalBlend[3];
    vec4 matDiffuse; vec4 matAmbient; vec4 matSpecular; vec4 matEmissive;
    vec4 ambient; vec4 misc; vec4 viewport; vec4 misc2; vec4 fogColor; vec4 tfactor;
    vec4 point; vec4 pointScale;
    Light lights[8];
    vec4 clipPlanes[6];
    vec4 bump[16];
    vec4 lodBias[2];
    uvec4 streams[8];
    uvec4 elements[${ELEMENTS}];
    uvec4 controls;
    uvec4 controls2;
    uvec4 stages[8];
    uvec4 stages2[8];
} u;

bool flag(uint bit) { return (u.controls.x & bit) != 0u; }

float fogFactor(uint mode, float depth) {
    if (mode == 1u) return clamp(exp(-u.misc2.x * depth), 0.0, 1.0);
    if (mode == 2u) {
        float d = u.misc2.x * depth;
        return clamp(exp(-d * d), 0.0, 1.0);
    }
    if (mode == 3u) {
        float range = u.misc.w - u.misc.z;
        if (range == 0.0) return 1.0;
        return clamp((u.misc.w - depth) / range, 0.0, 1.0);
    }
    return 1.0;
}
`;

export const vertex = (zeroToOne: boolean, clips: boolean) => /* glsl */ `${common(clips)}
uniform usampler2D vb;
uniform usampler2D ib;

out vec4 vDiffuse;
out vec4 vSpecular;
flat out vec4 vDiffuseFlat;
flat out vec4 vSpecularFlat;
out vec4 tc0; out vec4 tc1; out vec4 tc2; out vec4 tc3; out vec4 tc4; out vec4 tc5; out vec4 tc6; out vec4 tc7;
// Clip plane distances 0-3, then 4 and 5, the vertex fog factor and W
${clips ? 'out highp float gl_ClipDistance[6];' : 'out vec4 vClip0;'}
out vec4 vClip1;

uint data(usampler2D words, uint i) { return texelFetch(words, ivec2(int(i % ${DATA_WIDTH}u), int(i / ${DATA_WIDTH}u)), 0).r; }

bool has(uint reg) { return u.elements[reg].w != 0u; }

float halfword(uint at) {
    uint bits = (data(vb, at >> 2u) >> ((at & 2u) * 8u)) & 0xffffu;
    return float(int(bits << 16u) >> 16);
}

vec4 unpackColor(uint v) {
    return vec4(float(v & 255u), float((v >> 8u) & 255u), float((v >> 16u) & 255u), float(v >> 24u)) / 255.0;
}

// An element of a vertex, the missing components 0 and w 1 like Direct3D fills them
vec4 fetchElement(uint reg, uint index, vec4 fallback) {
    uvec4 e = u.elements[reg];
    if (e.w == 0u) return fallback;
    uvec4 s = u.streams[e.x];
    uint at = s.x * 4u + index * s.y + e.y;
    uint w = at >> 2u;
    switch (e.z) {
        case 0u: return vec4(uintBitsToFloat(data(vb, w)), 0.0, 0.0, 1.0);
        case 1u: return vec4(uintBitsToFloat(data(vb, w)), uintBitsToFloat(data(vb, w + 1u)), 0.0, 1.0);
        case 2u: return vec4(uintBitsToFloat(data(vb, w)), uintBitsToFloat(data(vb, w + 1u)), uintBitsToFloat(data(vb, w + 2u)), 1.0);
        case 3u: return vec4(uintBitsToFloat(data(vb, w)), uintBitsToFloat(data(vb, w + 1u)), uintBitsToFloat(data(vb, w + 2u)), uintBitsToFloat(data(vb, w + 3u)));
        // D3DCOLOR is B, G, R, A in memory
        case 4u: return unpackColor(data(vb, w)).zyxw;
        case 5u: return unpackColor(data(vb, w)) * 255.0;
        case 6u: return vec4(halfword(at), halfword(at + 2u), 0.0, 1.0);
        default: return vec4(halfword(at), halfword(at + 2u), halfword(at + 4u), halfword(at + 6u));
    }
}

// A texture coordinate set as four components, padded like Direct3D pads them for the texture transform
vec4 texcoords(uint index, uint which) {
    uint reg = 7u + min(which, 7u);
    uvec4 e = u.elements[reg];
    if (e.w == 0u) return vec4(0.0, 0.0, 1.0, 0.0);
    vec4 c = fetchElement(reg, index, vec4(0.0));
    // The components of the D3DVSDT type, SHORT2 has two
    uint size = e.z == ${T.SHORT2}u ? 2u : (e.z > 3u ? 4u : e.z + 1u);
    if (size < 4u) c[int(size)] = 1.0;
    for (uint i = size + 1u; i < 4u; i++) c[int(i)] = 0.0;
    return c;
}

vec4 material(uint source, vec4 fallback, vec4 c1, vec4 c2) {
    if (source == ${MCS.COLOR1}u) return c1;
    if (source == ${MCS.COLOR2}u) return c2;
    return fallback;
}

struct VertexGeometry {
    vec4 position;
    vec3 eye;
    vec3 normal;
    vec4 clip;
};

VertexGeometry vertexGeometry(uint index) {
    vec3 p = fetchElement(${E.POSITION}u, index, vec4(0.0, 0.0, 0.0, 1.0)).xyz;
    vec3 normal = fetchElement(${E.NORMAL}u, index, vec4(0.0)).xyz;
    if (flag(${F.TWEEN}u)) {
        p = mix(p, fetchElement(${E.POSITION2}u, index, vec4(p, 1.0)).xyz, u.pointScale.w);
        normal = mix(normal, fetchElement(${E.NORMAL2}u, index, vec4(normal, 0.0)).xyz, u.pointScale.w);
    }
    vec4 p4 = vec4(p, 1.0);
    vec3 eye;
    vec3 n;
    vec4 clip;
    uint blend = u.controls2.x;
    if (blend == 0u) {
        eye = (u.worldView * p4).xyz;
        n = (u.normalMat * vec4(normal, 0.0)).xyz;
        clip = u.wvp * p4;
    } else {
        // The weights of the first matrices from the vertex, the last one what remains
        vec4 weights = fetchElement(${E.BLENDWEIGHT}u, index, vec4(0.0));
        float rest = 1.0;
        eye = vec3(0.0);
        n = vec3(0.0);
        for (uint i = 0u; i <= blend; i++) {
            float weight = rest;
            if (i < blend) {
                weight = weights[int(i)];
                rest -= weight;
            }
            if (i == 0u) {
                eye += weight * (u.worldView * p4).xyz;
                n += weight * (u.normalMat * vec4(normal, 0.0)).xyz;
            } else {
                eye += weight * (u.worldViewBlend[i - 1u] * p4).xyz;
                n += weight * (u.normalBlend[i - 1u] * vec4(normal, 0.0)).xyz;
            }
        }
        clip = u.projection * vec4(eye, 1.0);
    }
    if (flag(${F.NORMALIZE}u)) n = normalize(n);
    return VertexGeometry(p4, eye, n, clip);
}

vec4 stageCoords(uint stage, uint flags, uint index, vec3 eye, vec3 n) {
    vec4 c;
    uint texgen = (flags >> 8u) & 0xffu;
    if (texgen == 1u) c = vec4(n, 1.0);
    else if (texgen == 2u) c = vec4(eye, 1.0);
    else if (texgen == 3u) c = vec4(reflect(flag(${F.LOCAL_VIEWER}u) ? normalize(eye) : vec3(0.0, 0.0, 1.0), n), 1.0);
    else c = texcoords(index, flags & 0xffu);
    if (!flag(${F.TRANSFORMED}u) && ((flags >> 16u) & 0xffu) != 0u) c = u.texMat[stage] * c;
    return c;
}

// Cut the coordinate circle at its largest gap so the primitive interpolates over the shortest arc.
float wrapCoord(float a, float b, float c) {
    float lo = min(a, min(b, c));
    float hi = max(a, max(b, c));
    float mid = max(min(a, b), min(max(a, b), c));
    float seam = 1.0 - (hi - lo);
    float lower = mid - lo;
    float upper = hi - mid;
    if (lower > seam && lower >= upper) return a < mid ? a + 1.0 : a;
    if (upper > seam && upper > lower) return a < hi ? a + 1.0 : a;
    return a;
}

void main() {
    uint vertexIndex = uint(gl_VertexID);
    uint points = u.controls2.y;
    bool isPoint = (points & ${P.POINTS}u) != 0u;
    uint primitiveSize = u.controls2.w;
    uint index = vertexIndex;
    if (isPoint) index = data(ib, u.controls2.z + vertexIndex / 6u);
    if (primitiveSize != 0u) index = data(ib, u.controls2.z + vertexIndex);
    vec4 vd = fetchElement(${E.DIFFUSE}u, index, vec4(1.0));
    vec4 vsp = fetchElement(${E.SPECULAR}u, index, vec4(0.0));
    vec4 tcs[8];
    vec3 eye = vec3(0.0);
    vec3 n = vec3(0.0);
    float fog = vsp.a;
    float size = has(${E.PSIZE}u) ? fetchElement(${E.PSIZE}u, index, vec4(1.0)).x : u.point.x;
    // The geometry of the vertex, then of the other vertices of a wrapped primitive, from one call the compiler
    // doesn't have to inline three times
    uint vertices[3] = uint[3](index, index, index);
    if (primitiveSize != 0u) {
        uint corner = vertexIndex % primitiveSize;
        uint first = u.controls2.z + vertexIndex - corner;
        vertices[1] = data(ib, first + (corner + 1u) % primitiveSize);
        vertices[2] = data(ib, first + (corner + 2u) % primitiveSize);
    }
    VertexGeometry geometry[3];
    uint computed = flag(${F.TRANSFORMED}u) ? 0u : primitiveSize != 0u ? 3u : 1u;
    for (uint k = 0u; k < 3u; k++) {
        geometry[k] = VertexGeometry(vec4(0.0), vec3(0.0), vec3(0.0), vec4(0.0));
        if (k < computed) geometry[k] = vertexGeometry(vertices[k]);
    }
    vec4 position;
    if (flag(${F.TRANSFORMED}u)) {
        vec4 pos = fetchElement(${E.POSITION}u, index, vec4(0.0, 0.0, 0.0, 1.0));
        float w = pos.w > 0.0 && pos.w < 1e30 ? 1.0 / pos.w : 1.0;
        // Direct3D's pixel centers are on whole coordinates, GL's half a pixel further
        vec2 ndc = vec2((pos.x + 0.5) / u.viewport.x * 2.0 - 1.0, 1.0 - (pos.y + 0.5) / u.viewport.y * 2.0);
        position = vec4(ndc * w, pos.z * w, w);
        vDiffuse = vd;
        vSpecular = vsp;
        ${clips ? 'for (int i = 0; i < 6; i++) gl_ClipDistance[i] = 1.0;' : 'vClip0 = vec4(1.0);'}
        vClip1 = vec4(1.0, 1.0, fog, w);
    } else {
        vec4 p4 = geometry[0].position;
        eye = geometry[0].eye;
        n = geometry[0].normal;
        vec4 clip = geometry[0].clip;
        clip.x += clip.w * u.viewport.z;
        clip.y -= clip.w * u.viewport.w;
        position = clip;
        vec3 toViewer = flag(${F.LOCAL_VIEWER}u) ? normalize(-eye) : vec3(0.0, 0.0, -1.0);
        if (flag(${F.LIGHTING}u)) {
            uint sources = u.controls.z;
            vec4 md = material(sources & 3u, u.matDiffuse, vd, vsp);
            vec4 ms = material((sources >> 2u) & 3u, u.matSpecular, vd, vsp);
            vec4 ma = material((sources >> 4u) & 3u, u.matAmbient, vd, vsp);
            vec4 me = material((sources >> 6u) & 3u, u.matEmissive, vd, vsp);
            vec3 dsum = vec3(0.0);
            vec3 ssum = vec3(0.0);
            vec3 asum = vec3(0.0);
            uint lights = (u.controls.y >> 12u) & 15u;
            for (uint i = 0u; i < lights; i++) {
                Light l = u.lights[i];
                uint kind = (u.controls.w >> (2u * i)) & 3u;
                vec3 ld;
                float att = 1.0;
                if (kind == 3u) {
                    ld = normalize(-l.direction.xyz);
                } else {
                    vec3 d = l.position.xyz - eye;
                    float dist = length(d);
                    ld = d / max(dist, 1e-6);
                    float denominator = l.atten.x + l.atten.y * dist + l.atten.z * dist * dist;
                    att = dist <= l.position.w ? 1.0 / max(denominator, 1e-6) : 0.0;
                    if (kind == 2u) {
                        float rho = dot(-ld, normalize(l.direction.xyz));
                        float cone = pow(clamp((rho - l.spot.y) / max(l.spot.x - l.spot.y, 1e-6), 0.0, 1.0), max(l.direction.w, 1e-6));
                        att *= rho > l.spot.x ? 1.0 : (rho <= l.spot.y ? 0.0 : cone);
                    }
                }
                asum += l.ambient.rgb * att;
                float ndl = dot(n, ld);
                if (ndl > 0.0) {
                    dsum += l.diffuse.rgb * ndl * att;
                    if (flag(${F.SPECULAR_LIGHTING}u)) {
                        vec3 h = normalize(ld + toViewer);
                        ssum += l.specular.rgb * pow(max(dot(n, h), 0.0), max(u.misc.x, 1e-6)) * att;
                    }
                }
            }
            vDiffuse = clamp(vec4(me.rgb + ma.rgb * (u.ambient.rgb + asum) + md.rgb * dsum, md.a), vec4(0.0), vec4(1.0));
            vSpecular = clamp(vec4(ms.rgb * ssum, ms.a), vec4(0.0), vec4(1.0));
        } else {
            vDiffuse = vd;
            vSpecular = vsp;
        }
        uint vertexFog = (u.controls.y >> 4u) & 15u;
        if (vertexFog != 0u) fog = fogFactor(vertexFog, flag(${F.RANGE_FOG}u) ? length(eye) : eye.z);
        vec4 wp = vec4((u.world * p4).xyz, 1.0);
        uint planes = (u.controls.y >> 16u) & 0x3fu;
        float d[6];
        for (uint i = 0u; i < 6u; i++) d[i] = (planes & (1u << i)) != 0u ? dot(u.clipPlanes[i], wp) : 1.0;
        ${clips ? 'for (int i = 0; i < 6; i++) gl_ClipDistance[i] = d[i];' : 'vClip0 = vec4(d[0], d[1], d[2], d[3]);'}
        vClip1 = vec4(d[4], d[5], fog, clip.w);
        // Points shrink with the distance by the scale factors
        if ((points & ${P.SCALE}u) != 0u) {
            float distance = length(eye);
            size = size / u.viewport.w * sqrt(1.0 / max(u.pointScale.x + u.pointScale.y * distance + u.pointScale.z * distance * distance, 1e-6));
        }
    }
    uint stageCount = (u.controls.y >> 24u) & 15u;
    for (uint i = 0u; i < 8u; i++) {
        tcs[i] = vec4(0.0);
        if (i >= stageCount) continue;
        uint flags = u.stages[i].z;
        vec4 c = stageCoords(i, flags, index, eye, n);
        uint mask = u.stages[i].w >> 4u;
        if (primitiveSize != 0u && mask != 0u) {
            vec4 b = stageCoords(i, flags, vertices[1], geometry[1].eye, geometry[1].normal);
            vec4 d = stageCoords(i, flags, vertices[2], geometry[2].eye, geometry[2].normal);
            for (int axis = 0; axis < 4; axis++) {
                if ((mask & (1u << uint(axis))) != 0u) c[axis] = wrapCoord(c[axis], b[axis], d[axis]);
            }
        }
        tcs[i] = c;
    }
    if (isPoint) {
        // A quad of the point's size in pixels around it, two triangles clockwise on the screen
        const vec2 corners[6] = vec2[6](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
        vec2 corner = corners[int(vertexIndex % 6u)];
        float halfSize = clamp(size, u.point.y, u.point.z) * 0.5;
        // Pretransformed vertices span the render target, the others the viewport
        vec2 pixel = flag(${F.TRANSFORMED}u) ? 2.0 / u.viewport.xy : 2.0 * u.viewport.zw;
        position = vec4(position.xy + corner * vec2(halfSize, -halfSize) * pixel * position.w, position.zw);
        if ((points & ${P.SPRITE}u) != 0u) {
            for (uint i = 0u; i < 8u; i++) tcs[i] = vec4(corner * 0.5 + 0.5, 0.0, 1.0);
        }
    }
    vDiffuseFlat = vDiffuse;
    vSpecularFlat = vSpecular;
    tc0 = tcs[0]; tc1 = tcs[1]; tc2 = tcs[2]; tc3 = tcs[3];
    tc4 = tcs[4]; tc5 = tcs[5]; tc6 = tcs[6]; tc7 = tcs[7];
    gl_Position = vec4(position.x, -position.y, ${zeroToOne ? 'position.z' : '2.0 * position.z - position.w'}, position.w);
}
`;

export const fragment = (key: ColorKey, clips: boolean) => /* glsl */ `${common(false)}
${Array.from({ length: STAGES }, (_, i) => `uniform sampler${i === 0 && key === 'cube' ? 'Cube' : '2D'} t${i}; uniform sampler${i === 0 && key === '2d' ? '2D' : 'Cube'} c${i};`).join('\n')}

in vec4 vDiffuse;
in vec4 vSpecular;
flat in vec4 vDiffuseFlat;
flat in vec4 vSpecularFlat;
in vec4 tc0; in vec4 tc1; in vec4 tc2; in vec4 tc3; in vec4 tc4; in vec4 tc5; in vec4 tc6; in vec4 tc7;
${clips ? '' : 'in vec4 vClip0;'}
in vec4 vClip1;
out vec4 fragColor;

vec4 argument(uint code, vec4 diffuse, vec4 current, vec4 texel, vec4 specular, vec4 temp) {
    vec4 value;
    switch (code & 0xfu) {
        case ${TA.DIFFUSE}u: value = diffuse; break;
        case ${TA.TEXTURE}u: value = texel; break;
        case ${TA.TFACTOR}u: value = u.tfactor; break;
        case ${TA.SPECULAR}u: value = specular; break;
        case ${TA.TEMP}u: value = temp; break;
        default: value = current; break;
    }
    if ((code & ${TA.ALPHAREPLICATE}u) != 0u) value = vec4(value.a);
    if ((code & ${TA.COMPLEMENT}u) != 0u) value = vec4(1.0) - value;
    return value;
}

vec4 operation(uint op, vec4 a0, vec4 a, vec4 b, vec4 diffuse, vec4 texel, vec4 current) {
    switch (op) {
        case ${TOP.SELECTARG1}u: case ${TOP.PREMODULATE}u: return a;
        case ${TOP.SELECTARG2}u: return b;
        case ${TOP.MODULATE}u: return a * b;
        case ${TOP.MODULATE2X}u: return a * b * 2.0;
        case ${TOP.MODULATE4X}u: return a * b * 4.0;
        case ${TOP.ADD}u: return a + b;
        case ${TOP.ADDSIGNED}u: return a + b - vec4(0.5);
        case ${TOP.ADDSIGNED2X}u: return (a + b - vec4(0.5)) * 2.0;
        case ${TOP.SUBTRACT}u: return a - b;
        case ${TOP.ADDSMOOTH}u: return a + b - a * b;
        case ${TOP.BLENDDIFFUSEALPHA}u: return mix(b, a, diffuse.a);
        case ${TOP.BLENDTEXTUREALPHA}u: return mix(b, a, texel.a);
        case ${TOP.BLENDFACTORALPHA}u: return mix(b, a, u.tfactor.a);
        case ${TOP.BLENDTEXTUREALPHAPM}u: return a + b * (1.0 - texel.a);
        case ${TOP.BLENDCURRENTALPHA}u: return mix(b, a, current.a);
        case ${TOP.MODULATEALPHA_ADDCOLOR}u: return a + vec4(a.a) * b;
        case ${TOP.MODULATECOLOR_ADDALPHA}u: return a * b + vec4(a.a);
        case ${TOP.MODULATEINVALPHA_ADDCOLOR}u: return vec4(1.0 - a.a) * b + a;
        case ${TOP.MODULATEINVCOLOR_ADDALPHA}u: return (vec4(1.0) - a) * b + vec4(a.a);
        case ${TOP.DOTPRODUCT3}u: return vec4(clamp(4.0 * dot(a.rgb - vec3(0.5), b.rgb - vec3(0.5)), 0.0, 1.0));
        case ${TOP.MULTIPLYADD}u: return a0 + a * b;
        case ${TOP.LERP}u: return a0 * a + (vec4(1.0) - a0) * b;
        default: return current;
    }
}

bool isBump(uint op) { return op == ${TOP.BUMPENVMAP}u || op == ${TOP.BUMPENVMAPLUMINANCE}u; }

// The coordinates of a stage, projected, and offset by the bump map of the stage before
vec2 coords(uint i, vec4 tc, vec4 previous) {
    uint c = u.stages[i].z;
    uint count = (c >> 16u) & 0xffu;
    vec2 uv = tc.xy;
    if ((c >> 24u) != 0u && count > 1u) uv = uv / tc[int(count - 1u)];
    if (i > 0u && isBump(u.stages[i - 1u].x & 0xffu)) {
        vec4 m = u.bump[2u * (i - 1u)];
        uv += vec2(m.x * previous.x + m.z * previous.y, m.y * previous.x + m.w * previous.y);
    }
    return uv;
}

bool compare(uint func, float a, float r) {
    switch (func) {
        case 1u: return false;
        case 2u: return a < r;
        case 3u: return a == r;
        case 4u: return a <= r;
        case 5u: return a > r;
        case 6u: return a != r;
        case 7u: return a >= r;
        default: return true;
    }
}

bool sampled(uint i, uint count) { return count > i && (u.stages[i].w & 1u) != 0u; }
bool cube(uint i) { return u.stages2[i].w != 0u; }
// Textures that don't sample as RGBA hold BGRA
vec4 rgba(uint i, vec4 texel) { return (u.stages[i].w & 2u) != 0u ? texel : texel.bgra; }

void main() {
    uint count = (u.controls.y >> 24u) & 15u;
    vec4 white = vec4(1.0);
    vec4 tex[8] = vec4[8](white, white, white, white, white, white, white, white);
    ${key ? 'float keyMask = 1.0;' : ''}
    float bias[8] = float[8](u.lodBias[0].x, u.lodBias[0].y, u.lodBias[0].z, u.lodBias[0].w,
        u.lodBias[1].x, u.lodBias[1].y, u.lodBias[1].z, u.lodBias[1].w);
${Array.from({ length: STAGES }, (_, i) => {
    const previous = i === 0 ? 'white' : `tex[${i - 1}]`;
    const sample = (cube: boolean, texture = cube ? `c${i}` : `t${i}`) =>
        `texture(${texture}, ${cube ? `tc${i}.xyz` : `coords(${i}u, tc${i}, ${previous})`}, bias[${i}])`;
    if (i === 0 && key) {
        const cube = key === 'cube';
        return `    if (sampled(0u, count)) {
            tex[0] = rgba(0u, ${sample(cube)});
            keyMask = ${sample(cube, cube ? 't0' : 'c0')}.a;
        }`;
    }
    return `    if (sampled(${i}u, count)) tex[${i}] = rgba(${i}u, cube(${i}u) ? ${sample(true)} : ${sample(false)});`;
}).join('\n')}

    bool isFlat = flag(${F.FLAT}u);
    vec4 diffuse = isFlat ? vDiffuseFlat : vDiffuse;
    vec4 specular = isFlat ? vSpecularFlat : vSpecular;
    vec4 current = diffuse;
    vec4 temp = vec4(0.0);
    for (uint i = 0u; i < count; i++) {
        uvec4 s = u.stages[i];
        uvec4 s2 = u.stages2[i];
        uint colorOp = s.x & 0xffu;
        if (isBump(colorOp)) continue;
        vec4 texel = tex[i];
        // BUMPENVMAPLUMINANCE scales the next texel by L times the scale plus the offset, V8U8 maps have an L of 1
        if (i > 0u && (u.stages[i - 1u].x & 0xffu) == ${TOP.BUMPENVMAPLUMINANCE}u) {
            vec4 l = u.bump[2u * (i - 1u) + 1u];
            texel = vec4(texel.rgb * clamp(l.x + l.y, 0.0, 1.0), texel.a);
        }
        vec4 c = operation(colorOp, argument(s2.x, diffuse, current, texel, specular, temp),
            argument((s.x >> 8u) & 0xffu, diffuse, current, texel, specular, temp),
            argument((s.x >> 16u) & 0xffu, diffuse, current, texel, specular, temp), diffuse, texel, current);
        vec4 a = operation(s.y & 0xffu, argument(s2.y, diffuse, current, texel, specular, temp),
            argument((s.y >> 8u) & 0xffu, diffuse, current, texel, specular, temp),
            argument((s.y >> 16u) & 0xffu, diffuse, current, texel, specular, temp), diffuse, texel, current);
        // DOTPRODUCT3 goes into the alpha too
        vec4 result = clamp(colorOp == ${TOP.DOTPRODUCT3}u ? c : vec4(c.rgb, a.a), vec4(0.0), vec4(1.0));
        // D3DTSS_RESULTARG: the stage's result in the current or the temporary reg
        if (s2.z == ${TA.TEMP}u) temp = result;
        else current = result;
    }
    if (flag(${F.SPECULAR_ADD}u)) current = vec4(min(current.rgb + specular.rgb, vec3(1.0)), current.a);
    if (flag(${F.FOG}u)) {
        uint table = (u.controls.y >> 8u) & 15u;
        float f = vClip1.z;
        if (table != 0u) f = fogFactor(table, flag(${F.FOG_W}u) ? vClip1.w : gl_FragCoord.z);
        current = vec4(mix(u.fogColor.rgb, current.rgb, f), current.a);
    }
    if (!compare(u.controls.y & 15u, round(current.a * 255.0), u.misc.y)) discard;
    ${clips ? '' : 'if (any(lessThan(vClip0, vec4(0.0))) || any(lessThan(vClip1.xy, vec2(0.0)))) discard;'}
    ${key ? 'if (keyMask < 0.5) discard;' : ''}
    fragColor = current.bgra;
}
`;
