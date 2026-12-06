/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The fixed function pipeline of Direct3D 7 and 8.1 that the backends' shaders run: where each vertex element comes
// from, and a draw's uniforms. Every setting is a uniform: the shaders pull each vertex element from its stream, then run
// the transforms, vertex blending, tweening, lights, fog, texgen, texture transforms, point sprites and the eight texture
// stages that the draw's uniforms select. Only blending, depth, stencil, culling and the topology remain pipeline state.
// Pretransformed vertices (XYZRHW) skip the vertex part, the runtime did it.

import type { Kind } from './dp2.ts';
import {
    CMP,
    color,
    FOG,
    MAX_CLIP_PLANES,
    MAX_LIGHTS,
    MCS,
    RS,
    SHADE,
    STAGES,
    State,
    TA,
    TOP,
    TSS,
    TTFF_PROJECTED,
} from './state.ts';

// The vertex elements of the fixed function pipeline, the registers of D3DVSDE_*
export const E = {
    POSITION: 0,
    BLENDWEIGHT: 1,
    NORMAL: 3,
    PSIZE: 4,
    DIFFUSE: 5,
    SPECULAR: 6,
    TEXCOORD0: 7,
    POSITION2: 15,
    NORMAL2: 16,
};
export const ELEMENTS = 17;
// D3DVSDT_*, the types of vertex elements
export const T = { FLOAT1: 0, FLOAT2: 1, FLOAT3: 2, FLOAT4: 3, D3DCOLOR: 4, UBYTE4: 5, SHORT2: 6, SHORT4: 7 };
export const MAX_STREAMS = 8;

export interface Element {
    stream: number;
    offset: number;
    type: number;
}

// Where each element of a vertex comes from, by register, and the stride of each stream
export interface VertexInput {
    transformed: boolean;
    elements: (Element | null)[];
    strides: number[];
}

const typeSize = (type: number) => [4, 8, 12, 16, 4, 4, 4, 8][type];

// An FVF as elements of stream 0. D3DFVF_PSIZE of DirectX 8 is the reserved dword of DirectX 7's D3DLVERTEX.
export function fvfInput(fvf: number, pointSize = false): VertexInput | null {
    const kind = fvf & 0xe;
    if (kind === 0) return null;
    const elements: (Element | null)[] = new Array(ELEMENTS).fill(null);
    let offset = 0;
    const take = (register: number, type: number) => {
        elements[register] = { stream: 0, offset, type };
        offset += typeSize(type);
    };
    take(E.POSITION, kind === 4 ? T.FLOAT4 : T.FLOAT3);
    // XYZB1 to XYZB5: betas after the position, with D3DFVF_LASTBETA_UBYTE4 the last are matrix indices
    const betas = kind >= 6 ? (kind - 4) / 2 : 0;
    const weights = fvf & 0x1000 ? betas - 1 : betas;
    if (weights > 0) take(E.BLENDWEIGHT, Math.min(weights, 4) - 1);
    if (betas) offset = 12 + betas * 4;
    if (fvf & 0x10) take(E.NORMAL, T.FLOAT3);
    if (fvf & 0x20) {
        if (pointSize) take(E.PSIZE, T.FLOAT1);
        else offset += 4;
    }
    if (fvf & 0x40) take(E.DIFFUSE, T.D3DCOLOR);
    if (fvf & 0x80) take(E.SPECULAR, T.D3DCOLOR);
    for (let i = 0; i < Math.min((fvf >> 8) & 0xf, 8); i++)
        take(E.TEXCOORD0 + i, [1, 2, 3, 0][(fvf >>> (16 + 2 * i)) & 3]);
    const strides = new Array(MAX_STREAMS).fill(0);
    strides[0] = offset;
    return { transformed: kind === 4, elements, strides };
}

// A DirectX 8 vertex shader declaration without function: the D3DVSD_* tokens of the streams and their elements. The
// strides are what the elements span, SETSTREAMSOURCE gives the real ones.
export function declarationInput(tokens: Uint32Array): VertexInput | null {
    const elements: (Element | null)[] = new Array(ELEMENTS).fill(null);
    const strides = new Array(MAX_STREAMS).fill(0);
    let stream = 0;
    for (let i = 0; i < tokens.length; i++) {
        const token = tokens[i];
        const kind = token >>> 29;
        if (kind === 7) break; // D3DVSD_TOKEN_END
        // D3DVSD_TOKEN_CONSTMEM and D3DVSD_TOKEN_EXT are followed by their data
        if (kind === 4) i += ((token >>> 25) & 0xf) * 4;
        else if (kind === 5) i += (token >>> 24) & 0x1f;
        else if (kind === 1) {
            // D3DVSD_TOKEN_STREAM, the tessellator streams aren't supported
            if (token & 0x10000000) return null;
            stream = token & 0xf;
            if (stream >= MAX_STREAMS) return null;
        } else if (kind === 2) {
            // D3DVSD_TOKEN_STREAMDATA: an element, or bytes to skip
            if (token & 0x10000000) {
                strides[stream] += ((token >>> 16) & 0xf) * 4;
                continue;
            }
            const type = (token >>> 16) & 0xf;
            const register = token & 0x1f;
            if (type > T.SHORT4 || register >= ELEMENTS) return null;
            elements[register] = { stream, offset: strides[stream], type };
            strides[stream] += typeSize(type);
        }
    }
    return { transformed: false, elements, strides };
}

// What a stage's bound texture tells the shader
export interface StageTexture {
    present: boolean;
    alpha: boolean;
    keyed: boolean;
    cube: boolean;
    // Samples as RGBA, WebGL2 keeps the others' channels as BGRA
    rgba: boolean;
}

// Word offsets of the uniforms, the shaders' structs have the same layout. Floats first, then u32 controls.
const U = {
    wvp: 0,
    worldView: 16,
    normal: 32,
    world: 48,
    texMat: 64,
    projection: 192,
    worldViewBlend: 208,
    normalBlend: 256,
    matDiffuse: 304,
    ambient: 320,
    misc: 324,
    viewport: 328,
    misc2: 332,
    fogColor: 336,
    tfactor: 340,
    point: 344,
    pointScale: 348,
    lights: 352,
    lightStride: 28,
    clipPlanes: 576,
    bump: 600,
    lodBias: 664,
    streams: 672,
    elements: 704,
    controls: 772,
    controls2: 776,
    stages: 780,
    stages2: 812,
    words: 844,
};
// One draw's uniforms in the buffer, at the alignment of dynamic offsets
export const UNIFORM_BYTES = 3584;
// Bits of the first control word
export const F = {
    TRANSFORMED: 1,
    LIGHTING: 2,
    NORMALIZE: 4,
    LOCAL_VIEWER: 8,
    SPECULAR_LIGHTING: 16,
    SPECULAR_ADD: 32,
    FOG: 64,
    FOG_W: 128,
    RANGE_FOG: 256,
    FLAT: 512,
    TWEEN: 2048,
};
// Bits of the point word, controls2.y
export const P = { POINTS: 1, SPRITE: 2, SCALE: 4 };

export function textureWrap(state: State, stage: number) {
    const set = state.stage(stage, TSS.TEXCOORDINDEX) & 0xffff;
    return set < STAGES ? state.rs[RS.WRAP0 + set] & 15 : 0;
}

// A stage's operation and arguments 0 to 2. Like Wine, an operation that reads the texture of a stage without one
// selects the current color instead.
function operation(present: boolean, op: number, arg0: number, arg1: number, arg2: number) {
    const texture = (arg: number) => (arg & 0xf) === TA.TEXTURE;
    if (
        !present &&
        ((texture(arg1) && op !== TOP.SELECTARG2) ||
            (texture(arg2) && op !== TOP.SELECTARG1) ||
            (texture(arg0) && (op === TOP.MULTIPLYADD || op === TOP.LERP)))
    )
        return [TOP.SELECTARG1, 0, TA.CURRENT, TA.CURRENT];
    return [op, arg0, arg1, arg2];
}

// Multiplies Direct3D's row vector matrices, a * b
function multiply(a: Float32Array, b: Float32Array) {
    const out = new Float32Array(16);
    for (let r = 0; r < 4; r++)
        for (let c = 0; c < 4; c++) {
            let sum = 0;
            for (let k = 0; k < 4; k++) sum += a[r * 4 + k] * b[k * 4 + c];
            out[r * 4 + c] = sum;
        }
    return out;
}

// The inverse transpose of the upper 3x3, which transforms normals
function normalMatrix(m: Float32Array) {
    const [a, b, c, d, e, f, g, h, i] = [m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]];
    const det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    const s = det === 0 ? 0 : 1 / det;
    // The inverse's transpose is the cofactor matrix over the determinant
    return new Float32Array([
        (e * i - f * h) * s,
        (f * g - d * i) * s,
        (d * h - e * g) * s,
        0,
        (c * h - b * i) * s,
        (a * i - c * g) * s,
        (b * g - a * h) * s,
        0,
        (b * f - c * e) * s,
        (c * d - a * f) * s,
        (a * e - b * d) * s,
        0,
        0,
        0,
        0,
        1,
    ]);
}

// A point and a direction through a matrix, for the lights in eye space
const point = (m: Float32Array, x: number, y: number, z: number, w: number) =>
    [0, 1, 2].map((c) => x * m[c] + y * m[4 + c] + z * m[8 + c] + w * m[12 + c]);

export interface Target {
    width: number;
    height: number;
    viewport: [number, number, number, number];
}

// The world matrices of vertex blending, D3DTS_WORLD and the three after it
const WORLD_MATRICES = [1, 4, 5, 6];

// Writes the uniforms of a draw at word `at`: the input's streams start at `firstWords` with `strides`, points are
// expanded from the indices at `firstIndex` when `points` is set
export function fillUniforms(
    f32: Float32Array,
    u32: Uint32Array,
    at: number,
    state: State,
    input: VertexInput,
    firstWords: number[],
    strides: number[],
    textures: StageTexture[],
    target: Target,
    kind: Kind,
    firstIndex: number,
) {
    const rs = state.rs;
    const rsf = state.rsFloat;
    const transformed = input.transformed;
    const points = kind === 'point';
    const view = state.transform(2);
    const projection = state.transform(3);
    const worldView = multiply(state.transform(1), view);
    f32.set(multiply(worldView, projection), at + U.wvp);
    f32.set(worldView, at + U.worldView);
    f32.set(normalMatrix(worldView), at + U.normal);
    f32.set(state.transform(1), at + U.world);
    for (let i = 0; i < STAGES; i++) f32.set(state.transform(16 + i), at + U.texMat + i * 16);
    f32.set(projection, at + U.projection);
    for (let i = 1; i < 4; i++) {
        const blended = multiply(state.transform(WORLD_MATRICES[i]), view);
        f32.set(blended, at + U.worldViewBlend + (i - 1) * 16);
        f32.set(normalMatrix(blended), at + U.normalBlend + (i - 1) * 16);
    }
    f32.set(state.material.subarray(0, 16), at + U.matDiffuse);
    f32.set(color(rs[RS.AMBIENT]), at + U.ambient);
    f32.set([state.material[16], rs[RS.ALPHAREF] & 255, rsf[RS.FOGSTART], rsf[RS.FOGEND]], at + U.misc);
    f32.set([target.width, target.height, 1 / target.viewport[2], 1 / target.viewport[3]], at + U.viewport);
    f32.set([rsf[RS.FOGDENSITY], 0, 0, 0], at + U.misc2);
    f32.set(color(rs[RS.FOGCOLOR]), at + U.fogColor);
    f32.set(color(rs[RS.TEXTUREFACTOR]), at + U.tfactor);
    f32.set(
        [rsf[RS.POINTSIZE], rsf[RS.POINTSIZE_MIN], Math.min(rsf[RS.POINTSIZE_MAX], MAX_POINT_SIZE), 0],
        at + U.point,
    );
    f32.set([rsf[RS.POINTSCALE_A], rsf[RS.POINTSCALE_B], rsf[RS.POINTSCALE_C], rsf[RS.TWEENFACTOR]], at + U.pointScale);

    const lights = transformed || !rs[RS.LIGHTING] ? [] : state.activeLights();
    let types = 0;
    lights.forEach((light, i) => {
        const d = light.data;
        const to = at + U.lights + i * U.lightStride;
        types |= (d[0] === 3 ? 3 : d[0] === 2 ? 2 : 1) << (2 * i);
        // D3DLIGHT7: type, diffuse 1-4, specular 5-8, ambient 9-12, position 13-15, direction 16-18, range 19,
        // falloff 20, attenuation 21-23, theta 24, phi 25
        f32.set(d.subarray(1, 13), to);
        f32.set([...point(view, d[13], d[14], d[15], 1), d[19]], to + 12);
        f32.set([...point(view, d[16], d[17], d[18], 0), d[20]], to + 16);
        f32.set([d[21], d[22], d[23], 0], to + 20);
        f32.set([Math.cos(d[24] / 2), Math.cos(d[25] / 2), 0, 0], to + 24);
    });
    for (let i = 0; i < MAX_CLIP_PLANES; i++) f32.set(state.clipPlanes[i], at + U.clipPlanes + i * 4);

    for (let i = 0; i < MAX_STREAMS; i++) u32.set([firstWords[i] ?? 0, strides[i] ?? 0, 0, 0], at + U.streams + i * 4);
    input.elements.forEach((e, i) =>
        u32.set(e ? [e.stream, e.offset, e.type, 1] : [0, 0, 0, 0], at + U.elements + i * 4),
    );

    let count = 0;
    let wrap = false;
    for (let i = 0; i < STAGES; i++) {
        const colorOp = state.stage(i, TSS.COLOROP);
        if (colorOp === TOP.DISABLE || colorOp === 0) break;
        let alphaOp = state.stage(i, TSS.ALPHAOP);
        let [aarg1, aarg2] = [state.stage(i, TSS.ALPHAARG1), state.stage(i, TSS.ALPHAARG2)];
        if (alphaOp === TOP.DISABLE || alphaOp === 0)
            [alphaOp, aarg1, aarg2] = [TOP.SELECTARG1, TA.CURRENT, TA.CURRENT];
        // DirectX 5's MODULATE: the texture's alpha when it has one, else the diffuse alpha
        if (i === 0 && state.legacyModulate) alphaOp = textures[0]?.alpha ? TOP.SELECTARG1 : TOP.SELECTARG2;
        const index = state.stage(i, TSS.TEXCOORDINDEX);
        // Pretransformed vertices skip the texture matrix, they still divide projected coordinates
        const flags = state.stage(i, TSS.TEXTURETRANSFORMFLAGS);
        const texgen = transformed ? 0 : (index >>> 16) & 0xff;
        const s = at + U.stages + i * 4;
        const present = textures[i]?.present ?? false;
        const color = operation(
            present,
            colorOp,
            state.stage(i, TSS.COLORARG0),
            state.stage(i, TSS.COLORARG1),
            state.stage(i, TSS.COLORARG2),
        );
        const alpha = operation(present, alphaOp, state.stage(i, TSS.ALPHAARG0), aarg1, aarg2);
        u32[s] = color[0] | ((color[2] & 0xff) << 8) | ((color[3] & 0xff) << 16);
        u32[s + 1] = alpha[0] | ((alpha[2] & 0xff) << 8) | ((alpha[3] & 0xff) << 16);
        u32[s + 2] =
            ((index & 0xff) | (texgen << 8) | ((flags & 0xff) << 16) | (flags & TTFF_PROJECTED ? 1 << 24 : 0)) >>> 0;
        const wrapMask = !points && present ? textureWrap(state, i) : 0;
        wrap ||= wrapMask !== 0;
        u32[s + 3] = (present ? 1 : 0) | (textures[i]?.rgba ? 2 : 0) | (wrapMask << 4);
        u32.set(
            [color[1] & 0xff, alpha[1] & 0xff, state.stage(i, TSS.RESULTARG) & 0xf, textures[i]?.cube ? 1 : 0],
            at + U.stages2 + i * 4,
        );
        f32.set(
            [
                state.stageFloat(i, TSS.BUMPENVMAT00),
                state.stageFloat(i, TSS.BUMPENVMAT01),
                state.stageFloat(i, TSS.BUMPENVMAT10),
                state.stageFloat(i, TSS.BUMPENVMAT11),
                state.stageFloat(i, TSS.BUMPENVLSCALE),
                state.stageFloat(i, TSS.BUMPENVLOFFSET),
                0,
                0,
            ],
            at + U.bump + i * 8,
        );
        f32[at + U.lodBias + i] = state.stageFloat(i, TSS.MIPMAPLODBIAS);
        count++;
    }

    const fog = rs[RS.FOGENABLE] !== 0;
    const lighting = !transformed && rs[RS.LIGHTING] !== 0;
    const blend = rs[RS.VERTEXBLEND];
    const bit = (on: unknown, value: number) => (on ? value : 0);
    u32[at + U.controls] =
        bit(transformed, F.TRANSFORMED) |
        bit(lighting, F.LIGHTING) |
        bit(rs[RS.NORMALIZENORMALS], F.NORMALIZE) |
        bit(rs[RS.LOCALVIEWER], F.LOCAL_VIEWER) |
        bit(lighting && rs[RS.SPECULARENABLE], F.SPECULAR_LIGHTING) |
        bit(rs[RS.SPECULARENABLE], F.SPECULAR_ADD) |
        bit(fog, F.FOG) |
        // W fog for perspective projections, which the caps claim: a projection set with SETTRANSFORM or, for
        // pretransformed vertices, the runtime's W range
        bit(projection[11] !== 0 || (transformed && (state.wrange[0] !== 1 || state.wrange[1] !== 1)), F.FOG_W) |
        bit(rs[RS.RANGEFOGENABLE], F.RANGE_FOG) |
        bit(rs[RS.SHADEMODE] === SHADE.FLAT, F.FLAT) |
        bit(!transformed && blend === VBF_TWEENING, F.TWEEN);
    const alphaFunc = rs[RS.ALPHATESTENABLE] ? rs[RS.ALPHAFUNC] || CMP.ALWAYS : CMP.ALWAYS;
    const vertexFog = fog && !transformed ? rs[RS.FOGVERTEXMODE] & 15 : FOG.NONE;
    const tableFog = fog ? rs[RS.FOGTABLEMODE] & 15 : FOG.NONE;
    const planes = transformed ? 0 : rs[RS.CLIPPLANEENABLE] & 0x3f;
    u32[at + U.controls + 1] =
        (alphaFunc |
            (vertexFog << 4) |
            (tableFog << 8) |
            (Math.min(lights.length, MAX_LIGHTS) << 12) |
            (planes << 16) |
            (count << 24)) >>>
        0;
    // The material sources, the vertex colors only when the vertices have them
    const has = (value: number) => input.elements[value === MCS.COLOR1 ? E.DIFFUSE : E.SPECULAR] !== null;
    const source = (value: number) => (rs[RS.COLORVERTEX] && has(value) ? value & 3 : MCS.MATERIAL);
    u32[at + U.controls + 2] = [
        rs[RS.DIFFUSEMATERIALSOURCE],
        rs[RS.SPECULARMATERIALSOURCE],
        rs[RS.AMBIENTMATERIALSOURCE],
        rs[RS.EMISSIVEMATERIALSOURCE],
    ].reduce((all, value, i) => all | (source(value) << (2 * i)), 0);
    u32[at + U.controls + 3] = types;
    // Vertex blending with 1 to 3 weights from the vertices, which need them
    const weights = !transformed && blend >= 1 && blend <= 3 && input.elements[E.BLENDWEIGHT] ? blend : 0;
    u32.set(
        [
            weights,
            bit(points, P.POINTS) |
                bit(points && rs[RS.POINTSPRITEENABLE], P.SPRITE) |
                bit(points && !transformed && rs[RS.POINTSCALEENABLE], P.SCALE),
            firstIndex,
            wrap ? (kind === 'line' ? 2 : 3) : 0,
        ],
        at + U.controls2,
    );
    return wrap;
}

const MAX_POINT_SIZE = 64;
// D3DRS_VERTEXBLEND's tweening
const VBF_TWEENING = 255;
