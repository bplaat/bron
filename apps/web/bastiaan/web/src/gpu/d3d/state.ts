/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The fixed function state of a Direct3D 7 context as DrawPrimitives2 sets it, with the values of d3dtypes.h

export const RS = {
    TEXTUREHANDLE: 1,
    TEXTUREADDRESS: 3,
    ZENABLE: 7,
    FILLMODE: 8,
    SHADEMODE: 9,
    ZWRITEENABLE: 14,
    ALPHATESTENABLE: 15,
    TEXTUREMAG: 17,
    TEXTUREMIN: 18,
    SRCBLEND: 19,
    DESTBLEND: 20,
    TEXTUREMAPBLEND: 21,
    CULLMODE: 22,
    ZFUNC: 23,
    ALPHAREF: 24,
    ALPHAFUNC: 25,
    ALPHABLENDENABLE: 27,
    FOGENABLE: 28,
    SPECULARENABLE: 29,
    FOGCOLOR: 34,
    FOGTABLEMODE: 35,
    FOGSTART: 36,
    FOGEND: 37,
    FOGDENSITY: 38,
    COLORKEYENABLE: 41,
    BORDERCOLOR: 43,
    TEXTUREADDRESSU: 44,
    TEXTUREADDRESSV: 45,
    MIPMAPLODBIAS: 46,
    ZBIAS: 47,
    RANGEFOGENABLE: 48,
    ANISOTROPY: 49,
    STENCILENABLE: 52,
    STENCILFAIL: 53,
    STENCILZFAIL: 54,
    STENCILPASS: 55,
    STENCILFUNC: 56,
    STENCILREF: 57,
    STENCILMASK: 58,
    STENCILWRITEMASK: 59,
    TEXTUREFACTOR: 60,
    WRAP0: 128,
    LIGHTING: 137,
    AMBIENT: 139,
    FOGVERTEXMODE: 140,
    COLORVERTEX: 141,
    LOCALVIEWER: 142,
    NORMALIZENORMALS: 143,
    DIFFUSEMATERIALSOURCE: 145,
    SPECULARMATERIALSOURCE: 146,
    AMBIENTMATERIALSOURCE: 147,
    EMISSIVEMATERIALSOURCE: 148,
    VERTEXBLEND: 151,
    CLIPPLANEENABLE: 152,
    POINTSIZE: 154,
    POINTSIZE_MIN: 155,
    POINTSPRITEENABLE: 156,
    POINTSCALEENABLE: 157,
    POINTSCALE_A: 158,
    POINTSCALE_B: 159,
    POINTSCALE_C: 160,
    POINTSIZE_MAX: 166,
    COLORWRITEENABLE: 168,
    TWEENFACTOR: 170,
    BLENDOP: 171,
} as const;
export const RENDER_STATES = 256;

export const TSS = {
    TEXTUREMAP: 0,
    COLOROP: 1,
    COLORARG1: 2,
    COLORARG2: 3,
    ALPHAOP: 4,
    ALPHAARG1: 5,
    ALPHAARG2: 6,
    BUMPENVMAT00: 7,
    BUMPENVMAT01: 8,
    BUMPENVMAT10: 9,
    BUMPENVMAT11: 10,
    TEXCOORDINDEX: 11,
    ADDRESS: 12,
    ADDRESSU: 13,
    ADDRESSV: 14,
    BORDERCOLOR: 15,
    MAGFILTER: 16,
    MINFILTER: 17,
    MIPFILTER: 18,
    MIPMAPLODBIAS: 19,
    MAXMIPLEVEL: 20,
    MAXANISOTROPY: 21,
    BUMPENVLSCALE: 22,
    BUMPENVLOFFSET: 23,
    TEXTURETRANSFORMFLAGS: 24,
    ADDRESSW: 25,
    COLORARG0: 26,
    ALPHAARG0: 27,
    RESULTARG: 28,
} as const;
export const STAGES = 8;
const STAGE_STATES = 32;

export const TOP = {
    DISABLE: 1,
    SELECTARG1: 2,
    SELECTARG2: 3,
    MODULATE: 4,
    MODULATE2X: 5,
    MODULATE4X: 6,
    ADD: 7,
    ADDSIGNED: 8,
    ADDSIGNED2X: 9,
    SUBTRACT: 10,
    ADDSMOOTH: 11,
    BLENDDIFFUSEALPHA: 12,
    BLENDTEXTUREALPHA: 13,
    BLENDFACTORALPHA: 14,
    BLENDTEXTUREALPHAPM: 15,
    BLENDCURRENTALPHA: 16,
    PREMODULATE: 17,
    MODULATEALPHA_ADDCOLOR: 18,
    MODULATECOLOR_ADDALPHA: 19,
    MODULATEINVALPHA_ADDCOLOR: 20,
    MODULATEINVCOLOR_ADDALPHA: 21,
    BUMPENVMAP: 22,
    BUMPENVMAPLUMINANCE: 23,
    DOTPRODUCT3: 24,
    MULTIPLYADD: 25,
    LERP: 26,
} as const;
export const TA = {
    DIFFUSE: 0,
    CURRENT: 1,
    TEXTURE: 2,
    TFACTOR: 3,
    SPECULAR: 4,
    TEMP: 5,
    COMPLEMENT: 0x10,
    ALPHAREPLICATE: 0x20,
};

export const CMP = { NEVER: 1, ALWAYS: 8 };
export const CULL = { NONE: 1, CW: 2, CCW: 3 };
export const FILL = { POINT: 1, WIREFRAME: 2, SOLID: 3 };
export const FOG = { NONE: 0, EXP: 1, EXP2: 2, LINEAR: 3 };
export const MCS = { MATERIAL: 0, COLOR1: 1, COLOR2: 2 };
export const SHADE = { FLAT: 1, GOURAUD: 2, PHONG: 3 };
export const TTFF_PROJECTED = 256;
export const MAX_LIGHTS = 8;
export const MAX_CLIP_PLANES = 6;

// D3DLIGHT7 in dwords: type, diffuse, specular, ambient, position, direction, range, falloff, attenuation 0-2, theta, phi
export const LIGHT_WORDS = 26;
// D3DMATERIAL7: diffuse, ambient, specular, emissive, power
export const MATERIAL_WORDS = 17;

// DirectX 8's D3DTS_WORLDMATRIX(0 to 3) as the world matrices of DirectX 7
const transformType = (kind: number) => (kind >= 256 && kind < 260 ? [1, 4, 5, 6][kind - 256] : kind);

const identity = () => new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);

export interface Light {
    data: Float32Array;
    enabled: boolean;
}

// One recorded change of a state block
export type Recorded =
    | { kind: 'rs'; state: number; value: number }
    | { kind: 'tss'; stage: number; state: number; value: number }
    | { kind: 'transform'; type: number; matrix: Float32Array }
    | { kind: 'material'; data: Float32Array }
    | { kind: 'light'; index: number; enabled: boolean | null; data: Float32Array | null }
    | { kind: 'viewport'; viewport: [number, number, number, number] }
    | { kind: 'zrange'; zrange: [number, number] }
    | { kind: 'wrange'; wrange: [number, number] }
    | { kind: 'clipplane'; index: number; plane: Float32Array };

export class State {
    rs = new Uint32Array(RENDER_STATES);
    rsFloat = new Float32Array(this.rs.buffer);
    tss = new Uint32Array(STAGES * STAGE_STATES);
    tssFloat = new Float32Array(this.tss.buffer);
    transforms = new Map<number, Float32Array>();
    material = new Float32Array(MATERIAL_WORDS);
    lights = new Map<number, Light>();
    viewport: [number, number, number, number] | null = null;
    zrange: [number, number] = [0, 1];
    // The W range of the projection that WINFO gives drivers of pretransformed vertices, 1 and 1 when it is affine
    wrange: [number, number] = [1, 1];
    clipPlanes = Array.from({ length: MAX_CLIP_PLANES }, () => new Float32Array(4));
    // Bumped on every change, draws with the same version share their pipeline and uniforms
    version = 0;

    constructor() {
        const rs = this.rs;
        rs[RS.ZENABLE] = 1;
        rs[RS.FILLMODE] = FILL.SOLID;
        rs[RS.SHADEMODE] = SHADE.GOURAUD;
        rs[RS.ZWRITEENABLE] = 1;
        rs[RS.SRCBLEND] = 2;
        rs[RS.DESTBLEND] = 1;
        rs[RS.CULLMODE] = CULL.CCW;
        rs[RS.ZFUNC] = 4;
        rs[RS.ALPHAFUNC] = CMP.ALWAYS;
        this.rsFloat[RS.FOGEND] = 1;
        this.rsFloat[RS.FOGDENSITY] = 1;
        rs[RS.TEXTUREFACTOR] = 0xffffffff;
        rs[RS.STENCILFUNC] = CMP.ALWAYS;
        rs[RS.STENCILFAIL] = rs[RS.STENCILZFAIL] = rs[RS.STENCILPASS] = 1;
        rs[RS.STENCILMASK] = rs[RS.STENCILWRITEMASK] = 0xffffffff;
        rs[RS.LIGHTING] = 1;
        rs[RS.COLORVERTEX] = 1;
        rs[RS.LOCALVIEWER] = 1;
        rs[RS.DIFFUSEMATERIALSOURCE] = MCS.COLOR1;
        rs[RS.SPECULARMATERIALSOURCE] = MCS.COLOR2;
        this.rsFloat[RS.POINTSIZE] = 1;
        this.rsFloat[RS.POINTSIZE_MAX] = 64;
        this.rsFloat[RS.POINTSCALE_A] = 1;
        rs[RS.COLORWRITEENABLE] = 0xf;
        rs[RS.BLENDOP] = 1;
        for (let stage = 0; stage < STAGES; stage++) {
            const set = (state: number, value: number) => (this.tss[stage * STAGE_STATES + state] = value);
            set(TSS.COLOROP, stage === 0 ? TOP.MODULATE : TOP.DISABLE);
            set(TSS.COLORARG1, TA.TEXTURE);
            set(TSS.COLORARG2, TA.CURRENT);
            set(TSS.ALPHAOP, stage === 0 ? TOP.SELECTARG1 : TOP.DISABLE);
            set(TSS.ALPHAARG1, TA.TEXTURE);
            set(TSS.ALPHAARG2, TA.CURRENT);
            set(TSS.COLORARG0, TA.CURRENT);
            set(TSS.ALPHAARG0, TA.CURRENT);
            set(TSS.RESULTARG, TA.CURRENT);
            set(TSS.TEXCOORDINDEX, stage);
            set(TSS.ADDRESSU, 1);
            set(TSS.ADDRESSV, 1);
            set(TSS.MAGFILTER, 1);
            set(TSS.MINFILTER, 1);
            set(TSS.MIPFILTER, 1);
            set(TSS.MAXANISOTROPY, 1);
        }
    }

    // The state as plain data for a saved session, and back
    snapshot() {
        const { rs, tss, transforms, material, lights, viewport, zrange, wrange, clipPlanes, legacyModulate } = this;
        return structuredClone({
            rs,
            tss,
            transforms,
            material,
            lights,
            viewport,
            zrange,
            wrange,
            clipPlanes,
            legacyModulate,
        });
    }

    static from(snapshot: ReturnType<State['snapshot']>) {
        const state = new State();
        state.rs.set(snapshot.rs);
        state.tss.set(snapshot.tss);
        state.transforms = snapshot.transforms;
        state.material.set(snapshot.material);
        state.lights = snapshot.lights;
        state.viewport = snapshot.viewport;
        state.zrange = snapshot.zrange;
        state.wrange = snapshot.wrange ?? [1, 1];
        state.clipPlanes = snapshot.clipPlanes;
        state.legacyModulate = snapshot.legacyModulate;
        return state;
    }

    stage(stage: number, state: number) {
        return this.tss[stage * STAGE_STATES + state];
    }

    stageFloat(stage: number, state: number) {
        return this.tssFloat[stage * STAGE_STATES + state];
    }

    transform(kind: number) {
        const type = transformType(kind);
        let matrix = this.transforms.get(type);
        if (!matrix) this.transforms.set(type, (matrix = identity()));
        return matrix;
    }

    setRenderState(state: number, value: number) {
        if (state >= RENDER_STATES) return;
        this.rs[state] = value;
        this.version++;
        // The texture states of DirectX 5 and before set stage 0
        const stage0 = (tss: number, v: number) => (this.tss[tss] = v);
        switch (state) {
            case RS.TEXTUREHANDLE:
                stage0(TSS.TEXTUREMAP, value);
                break;
            case RS.TEXTUREADDRESS:
                stage0(TSS.ADDRESSU, value);
                stage0(TSS.ADDRESSV, value);
                break;
            case RS.TEXTUREADDRESSU:
                stage0(TSS.ADDRESSU, value);
                break;
            case RS.TEXTUREADDRESSV:
                stage0(TSS.ADDRESSV, value);
                break;
            case RS.TEXTUREMAG:
                stage0(TSS.MAGFILTER, value === 1 ? 1 : 2);
                break;
            case RS.TEXTUREMIN: {
                // D3DFILTER_NEAREST, LINEAR, MIPNEAREST, MIPLINEAR, LINEARMIPNEAREST, LINEARMIPLINEAR
                const [min, mip] = [
                    [1, 1],
                    [2, 1],
                    [1, 2],
                    [2, 2],
                    [1, 3],
                    [2, 3],
                ][Math.min(Math.max(value, 1), 6) - 1];
                stage0(TSS.MINFILTER, min);
                stage0(TSS.MIPFILTER, mip);
                break;
            }
            case RS.TEXTUREMAPBLEND:
                this.legacyBlend(value);
                break;
            case RS.BORDERCOLOR:
                stage0(TSS.BORDERCOLOR, value);
                break;
            case RS.MIPMAPLODBIAS:
                stage0(TSS.MIPMAPLODBIAS, value);
                break;
            case RS.ANISOTROPY:
                stage0(TSS.MAXANISOTROPY, value);
                break;
        }
    }

    // D3DTBLEND_* as stage 0 operations, MODULATE takes the texture's alpha when it has one, see legacyModulate
    legacyModulate = false;
    private legacyBlend(blend: number) {
        const set = (state: number, value: number) => (this.tss[state] = value);
        const [color, alpha, carg2] = (
            {
                1: [TOP.SELECTARG1, TOP.SELECTARG1, TA.DIFFUSE], // DECAL
                2: [TOP.MODULATE, TOP.SELECTARG1, TA.DIFFUSE], // MODULATE
                3: [TOP.BLENDTEXTUREALPHA, TOP.SELECTARG2, TA.DIFFUSE], // DECALALPHA
                4: [TOP.MODULATE, TOP.MODULATE, TA.DIFFUSE], // MODULATEALPHA
                5: [TOP.SELECTARG1, TOP.SELECTARG2, TA.DIFFUSE], // DECALMASK
                6: [TOP.MODULATE, TOP.SELECTARG1, TA.DIFFUSE], // MODULATEMASK
                7: [TOP.SELECTARG1, TOP.SELECTARG1, TA.DIFFUSE], // COPY
                8: [TOP.ADD, TOP.SELECTARG2, TA.DIFFUSE], // ADD
            } as Record<number, number[]>
        )[blend] ?? [TOP.MODULATE, TOP.SELECTARG1, TA.DIFFUSE];
        set(TSS.COLOROP, color);
        set(TSS.COLORARG1, TA.TEXTURE);
        set(TSS.COLORARG2, carg2);
        set(TSS.ALPHAOP, alpha);
        set(TSS.ALPHAARG1, TA.TEXTURE);
        set(TSS.ALPHAARG2, TA.DIFFUSE);
        this.legacyModulate = blend === 2 || blend === 6;
    }

    setStageState(stage: number, state: number, value: number) {
        if (stage >= STAGES || state >= STAGE_STATES) return;
        // D3DTSS_ADDRESS sets both directions
        if (state === TSS.ADDRESS) {
            this.tss[stage * STAGE_STATES + TSS.ADDRESSU] = value;
            this.tss[stage * STAGE_STATES + TSS.ADDRESSV] = value;
        }
        this.tss[stage * STAGE_STATES + state] = value;
        if (stage === 0 && (state === TSS.COLOROP || state === TSS.ALPHAOP)) this.legacyModulate = false;
        this.version++;
    }

    setTransform(kind: number, matrix: Float32Array) {
        this.transforms.set(transformType(kind), matrix.slice());
        this.version++;
    }

    // D3DHAL_DP2MULTIPLYTRANSFORM's result: the matrix times the current one
    multiplied(kind: number, matrix: Float32Array) {
        const current = this.transform(kind);
        const out = new Float32Array(16);
        for (let r = 0; r < 4; r++)
            for (let c = 0; c < 4; c++)
                for (let k = 0; k < 4; k++) out[r * 4 + c] += matrix[r * 4 + k] * current[k * 4 + c];
        return out;
    }

    setMaterial(data: Float32Array) {
        this.material.set(data);
        this.version++;
    }

    setLight(index: number, enabled: boolean | null, data: Float32Array | null) {
        let light = this.lights.get(index);
        if (!light) this.lights.set(index, (light = { data: new Float32Array(LIGHT_WORDS), enabled: false }));
        if (light.data[0] === 0) light.data[0] = 1;
        if (enabled !== null) light.enabled = enabled;
        if (data) light.data.set(data);
        this.version++;
    }

    setViewport(viewport: [number, number, number, number]) {
        this.viewport = viewport;
        this.version++;
    }

    setZRange(zrange: [number, number]) {
        this.zrange = zrange;
        this.version++;
    }

    setClipPlane(index: number, plane: Float32Array) {
        if (index < MAX_CLIP_PLANES) this.clipPlanes[index].set(plane);
        this.version++;
    }

    // The enabled lights, at most eight as the caps say
    activeLights() {
        return [...this.lights.values()].filter((light) => light.enabled).slice(0, MAX_LIGHTS);
    }

    apply(change: Recorded) {
        switch (change.kind) {
            case 'rs':
                return this.setRenderState(change.state, change.value);
            case 'tss':
                return this.setStageState(change.stage, change.state, change.value);
            case 'transform':
                return this.setTransform(change.type, change.matrix);
            case 'material':
                return this.setMaterial(change.data);
            case 'light':
                return this.setLight(change.index, change.enabled, change.data);
            case 'viewport':
                return this.setViewport(change.viewport);
            case 'zrange':
                return this.setZRange(change.zrange);
            case 'wrange':
                this.wrange = change.wrange;
                this.version++;
                return;
            case 'clipplane':
                return this.setClipPlane(change.index, change.plane);
        }
    }

    // D3DHAL_STATESETCREATE: a state block of D3DSBT_ALL, PIXELSTATE or VERTEXSTATE with the current values
    createBlock(type: number): Recorded[] {
        const [pixel, vertex] = [type !== SBT.VERTEXSTATE, type !== SBT.PIXELSTATE];
        const block: Recorded[] = [];
        const rs = new Set([...(pixel ? PIXEL_RS : []), ...(vertex ? VERTEX_RS : [])]);
        for (const state of rs) block.push({ kind: 'rs', state, value: 0 });
        const tss = [...(type === SBT.ALL ? [TSS.TEXTUREMAP] : []), ...(pixel ? PIXEL_TSS : VERTEX_TSS)];
        for (let stage = 0; stage < STAGES; stage++)
            for (const state of tss) block.push({ kind: 'tss', stage, state, value: 0 });
        if (vertex)
            for (const index of this.lights.keys()) block.push({ kind: 'light', index, enabled: null, data: null });
        if (type === SBT.ALL) {
            for (const type of [1, 2, 3, 4, 5, 6, 16, 17, 18, 19, 20, 21, 22, 23])
                block.push({ kind: 'transform', type, matrix: identity() });
            block.push({ kind: 'material', data: this.material });
            if (this.viewport) block.push({ kind: 'viewport', viewport: this.viewport });
            block.push({ kind: 'zrange', zrange: this.zrange });
            for (let index = 0; index < MAX_CLIP_PLANES; index++)
                block.push({ kind: 'clipplane', index, plane: this.clipPlanes[index] });
        }
        return block.map((recorded) => this.capture(recorded));
    }

    // The current value of what a state block recorded, for D3DHAL_STATESETCAPTURE
    capture(change: Recorded): Recorded {
        switch (change.kind) {
            case 'rs':
                return { ...change, value: this.rs[change.state] };
            case 'tss':
                return { ...change, value: this.stage(change.stage, change.state) };
            case 'transform':
                return { ...change, matrix: this.transform(change.type).slice() };
            case 'material':
                return { ...change, data: this.material.slice() };
            case 'light': {
                const light = this.lights.get(change.index);
                return { ...change, enabled: light?.enabled ?? false, data: light?.data.slice() ?? null };
            }
            case 'viewport':
                return this.viewport ? { ...change, viewport: this.viewport } : change;
            case 'zrange':
                return { ...change, zrange: this.zrange };
            case 'wrange':
                return { ...change, wrange: this.wrange };
            case 'clipplane':
                return { ...change, plane: this.clipPlanes[change.index].slice() };
        }
    }
}

// D3DSTATEBLOCKTYPE
const SBT = { ALL: 1, PIXELSTATE: 2, VERTEXSTATE: 3 };
// The render and texture stage states of DirectX 8's pixel and vertex state blocks, D3DSBT_ALL has both and the
// textures
const PIXEL_RS = [
    RS.ZENABLE,
    RS.FILLMODE,
    RS.SHADEMODE,
    10, // LINEPATTERN
    RS.ZWRITEENABLE,
    RS.ALPHATESTENABLE,
    16, // LASTPIXEL
    RS.SRCBLEND,
    RS.DESTBLEND,
    RS.ZFUNC,
    RS.ALPHAREF,
    RS.ALPHAFUNC,
    26, // DITHERENABLE
    RS.ALPHABLENDENABLE,
    RS.FOGSTART,
    RS.FOGEND,
    RS.FOGDENSITY,
    RS.ZBIAS,
    RS.STENCILENABLE,
    RS.STENCILFAIL,
    RS.STENCILZFAIL,
    RS.STENCILPASS,
    RS.STENCILFUNC,
    RS.STENCILREF,
    RS.STENCILMASK,
    RS.STENCILWRITEMASK,
    RS.TEXTUREFACTOR,
    ...Array.from({ length: 8 }, (_, i) => RS.WRAP0 + i),
    RS.COLORWRITEENABLE,
    RS.BLENDOP,
];
const VERTEX_RS = [
    RS.SHADEMODE,
    RS.SPECULARENABLE,
    RS.CULLMODE,
    RS.FOGENABLE,
    RS.FOGCOLOR,
    RS.FOGTABLEMODE,
    RS.FOGSTART,
    RS.FOGEND,
    RS.FOGDENSITY,
    RS.RANGEFOGENABLE,
    RS.AMBIENT,
    RS.COLORVERTEX,
    RS.FOGVERTEXMODE,
    136, // CLIPPING
    RS.LIGHTING,
    RS.NORMALIZENORMALS,
    RS.LOCALVIEWER,
    RS.EMISSIVEMATERIALSOURCE,
    RS.AMBIENTMATERIALSOURCE,
    RS.DIFFUSEMATERIALSOURCE,
    RS.SPECULARMATERIALSOURCE,
    RS.VERTEXBLEND,
    RS.CLIPPLANEENABLE,
    153, // SOFTWAREVERTEXPROCESSING
    RS.POINTSIZE,
    RS.POINTSIZE_MIN,
    RS.POINTSPRITEENABLE,
    RS.POINTSCALEENABLE,
    RS.POINTSCALE_A,
    RS.POINTSCALE_B,
    RS.POINTSCALE_C,
    161, // MULTISAMPLEANTIALIAS
    162, // MULTISAMPLEMASK
    163, // PATCHEDGESTYLE
    164, // PATCHSEGMENTS
    RS.POINTSIZE_MAX,
    167, // INDEXEDVERTEXBLENDENABLE
    RS.TWEENFACTOR,
];
// DirectX 8's stage states, D3DTSS_ADDRESS is DirectX 7's
const PIXEL_TSS = Array.from({ length: TSS.RESULTARG }, (_, i) => i + 1).filter((state) => state !== TSS.ADDRESS);
const VERTEX_TSS = [TSS.TEXCOORDINDEX, TSS.TEXTURETRANSFORMFLAGS];

// D3DCOLOR (0xAARRGGBB) as RGBA floats
export const color = (value: number): [number, number, number, number] => [
    ((value >>> 16) & 255) / 255,
    ((value >>> 8) & 255) / 255,
    (value & 255) / 255,
    (value >>> 24) / 255,
];
