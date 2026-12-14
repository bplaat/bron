/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// A Direct3D context: its state, and the draws of one DrawPrimitives2 call batched into render passes, which the
// backend renders. The shader is the same for every draw, the draws differ in their uniforms and fixed function state.

import { writeLinear } from '../../guest-memory.ts';
import { GPU_D3D_CUBE, GPU_D3D_RENDER_TARGET, GPU_D3D_TEXTURE } from '../protocol.ts';
import { ColorWrite, type Backend, type Pass, type PipelineState, type SamplerState } from './backends/backend.ts';
import {
    decode as decodeDp2,
    fanEdges,
    Indices,
    primitives,
    type Kind,
    type Rect,
    type Sink,
    type StateBlocks,
} from './dp2.ts';
import { bytesPerPixel, hasAlpha, hasStencil, isDxt, spanBytes } from './formats.ts';
import {
    declarationInput,
    fillUniforms,
    fvfInput,
    MAX_STREAMS,
    textureWrap,
    UNIFORM_BYTES,
    type StageTexture,
    type VertexInput,
} from './pipeline.ts';
import { color, CULL, FILL, RS, SHADE, STAGES, State, TSS } from './state.ts';
import { Surface, Surfaces } from './surfaces.ts';

const COMPARE: GPUCompareFunction[] = [
    'never',
    'less',
    'equal',
    'less-equal',
    'greater',
    'not-equal',
    'greater-equal',
    'always',
];
const BLEND: GPUBlendFactor[] = [
    'zero',
    'one',
    'src',
    'one-minus-src',
    'src-alpha',
    'one-minus-src-alpha',
    'dst-alpha',
    'one-minus-dst-alpha',
    'dst',
    'one-minus-dst',
    'src-alpha-saturated',
];
const STENCIL: GPUStencilOperation[] = [
    'keep',
    'zero',
    'replace',
    'increment-clamp',
    'decrement-clamp',
    'invert',
    'increment-wrap',
    'decrement-wrap',
];
// WRAP, MIRROR, CLAMP, BORDER and MIRRORONCE, WebGPU has no borders
const ADDRESS: GPUAddressMode[] = ['repeat', 'mirror-repeat', 'clamp-to-edge', 'clamp-to-edge', 'mirror-repeat'];
const BLEND_OP: GPUBlendOperation[] = ['add', 'subtract', 'reverse-subtract', 'min', 'max'];
const D3DCLEAR = { TARGET: 1, ZBUFFER: 2, STENCIL: 4 };
// The SETPALETTE flag of palettes whose entries have alpha in their flags
const DDRAWIPAL_ALPHA = 0x2000;
// A start vertex plus a 16 bit index
const MAX_VERTICES = 0x20000;
// The vertex or index words after which a batch renders before its next draw. A frame of thousands of draws stays far
// below what the backends hold: WebGL2's data textures can be as small as 2048 rows of 2048 words.
const BATCH_WORDS = 1 << 21;
// The interface versions of the Direct3D runtimes a context is created by
export const RUNTIME_DX7 = 3;
export const RUNTIME_DX8 = 4;

// Growable typed storage for one batch
class Words {
    data = new Uint32Array(1 << 14);
    length = 0;

    reserve(count: number) {
        if (this.length + count > this.data.length) {
            let size = this.data.length;
            while (size < this.length + count) size *= 2;
            const grown = new Uint32Array(size);
            grown.set(this.data.subarray(0, this.length));
            this.data = grown;
        }
        const at = this.length;
        this.length += count;
        return at;
    }

    get floats() {
        return new Float32Array(this.data.buffer);
    }

    get view() {
        return this.data.subarray(0, this.length);
    }
}

// Where a stream's vertices come from: a vertex buffer surface, or the call's own vertices
type Source = { handle: number; stride: number } | { handle: null; stride: number };

export class Context {
    id: number;
    local: number;
    pid: number;
    // The interface version of the runtime, DirectX 8 and later send the D3DTEXF values of the filters
    runtime: number;
    state = new State();
    blocks: StateBlocks = new Map();
    recording: { handle: number | null } = { handle: null };
    target = 0;
    zbuffer = 0;
    // DirectX 8: the vertex shader (an FVF, or the handle of a declaration), streams and indices
    private vertexShader = 0;
    private declarations = new Map<number, VertexInput | null>();
    private streams: (Source | null)[] = new Array(MAX_STREAMS).fill(null);
    private indices: { handle: number; stride: number } | null = null;
    private backend: Backend;
    private surfaces: Surfaces;
    // The batch of the running DrawPrimitives2 call
    private vertexWords = new Words();
    private indexWords = new Words();
    private uniformWords = new Words();
    private passes: Pass[] = [];
    private scratch = new Indices();
    // The call's FVF for DirectX 7's primitives, and its vertices
    private legacy: VertexInput | null = null;
    private loadVertices: (offset: number, length: number) => Uint8Array | null = () => null;
    // The vertices read in this call by source: the range of vertices and where they start in the batch
    private loaded = new Map<string, { from: number; to: number; firstWord: number }>();

    constructor(id: number, local: number, pid: number, runtime: number, backend: Backend, surfaces: Surfaces) {
        this.id = id;
        this.local = local;
        this.pid = pid;
        this.runtime = runtime;
        this.backend = backend;
        this.surfaces = surfaces;
        // D3DTEXF_NONE is the default mip filter of DirectX 8
        if (runtime >= RUNTIME_DX8) for (let i = 0; i < STAGES; i++) this.state.setStageState(i, TSS.MIPFILTER, 0);
    }

    surface(handle: number) {
        return this.surfaces.find(this.local, handle)?.surface ?? null;
    }

    // What a saved session keeps of the context, its GPU objects come back on their own
    snapshot() {
        const {
            id,
            local,
            pid,
            runtime,
            target,
            zbuffer,
            blocks,
            recording,
            vertexShader,
            declarations,
            streams,
            indices,
        } = this;
        const plain = {
            id,
            local,
            pid,
            runtime,
            target,
            zbuffer,
            blocks,
            recording,
            vertexShader,
            declarations,
            streams,
            indices,
        };
        return { ...structuredClone(plain), state: this.state.snapshot() };
    }

    static from(snapshot: ReturnType<Context['snapshot']>, backend: Backend, surfaces: Surfaces) {
        // Sessions saved before the runtime was kept have DirectX 7's filters
        const runtime = snapshot.runtime ?? RUNTIME_DX7;
        const context = new Context(snapshot.id, snapshot.local, snapshot.pid, runtime, backend, surfaces);
        Object.assign(context, {
            ...snapshot,
            runtime,
            state: State.from(snapshot.state),
        });
        return context;
    }

    // One DrawPrimitives2 call of the commands at guest address `base`: the render states to write back into the
    // runtime's array
    execute(
        commands: Uint8Array,
        base: number,
        fvf: number,
        loadVertices: (offset: number, length: number) => Uint8Array | null,
    ) {
        this.legacy = fvfInput(fvf);
        this.loadVertices = loadVertices;
        this.loaded.clear();
        const sink: Sink = {
            primitives: (kind, indices, immediate) => this.legacyPrimitives(kind, indices, immediate),
            clear: (flags, color, depth, stencil, rects) => this.clear(flags, color, depth, stencil, rects),
            setRenderTarget: (target, zbuffer) => {
                this.target = target;
                this.zbuffer = zbuffer;
            },
            texBlt: (dst, src, x, y, rect) => {
                this.flush();
                this.texBlt(dst, src, x, y, rect);
            },
            setPalette: (palette, flags, surface) => {
                const found = this.surface(surface);
                if (found) {
                    const alpha = (flags & DDRAWIPAL_ALPHA) !== 0;
                    if (found.palette === palette && found.paletteAlpha === alpha) return;
                    this.flush();
                    found.palette = palette;
                    found.paletteAlpha = alpha;
                    found.cpuNewer = true;
                }
            },
            updatePalette: (palette, start, entries) => {
                this.flush();
                const key = `${this.local}:${palette}`;
                let table = this.surfaces.palettes.get(key);
                if (!table) this.surfaces.palettes.set(key, (table = new Uint8Array(256 * 4)));
                // PALETTEENTRY is red, green, blue, flags; the table is BGRA with the flags as alpha, which
                // only palettes of DDRAWIPAL_ALPHA have
                for (let i = 0; i < entries.length / 4 && start + i < 256; i++)
                    table.set(
                        [entries[i * 4 + 2], entries[i * 4 + 1], entries[i * 4], entries[i * 4 + 3]],
                        (start + i) * 4,
                    );
                for (const surface of this.surfaces.all)
                    if (surface.local === this.local && surface.palette === palette) surface.cpuNewer = true;
            },
            // Declarations with a function are vertex shaders, which the caps don't claim
            createVertexShader: (handle, declaration, codeSize) =>
                this.declarations.set(handle, codeSize ? null : declarationInput(declaration)),
            deleteVertexShader: (handle) => this.declarations.delete(handle),
            // The vertex input is part of a draw's uniforms like the state
            setVertexShader: (handle) => {
                this.vertexShader = handle;
                this.state.version++;
            },
            setStreamSource: (stream, handle, stride) => {
                if (stream < MAX_STREAMS) this.streams[stream] = { handle, stride };
                this.state.version++;
            },
            setIndices: (handle, stride) => (this.indices = { handle, stride }),
            draw: (type, start, count, bytes, edges) => this.draw(type, start, count, bytes, edges),
            drawIndexed: (type, base, start, count, bytes) => this.drawIndexed(type, base, start, count, bytes),
            bufferBlt: (dst, src, offset, srcOffset, size) => {
                this.flush();
                this.bufferBlt(dst, src, offset, srcOffset, size);
            },
            dirty: (handle) => {
                const found = this.surface(handle);
                if (found) found.cpuNewer = true;
            },
        };
        try {
            return decodeDp2(
                commands,
                MAX_VERTICES,
                this.legacy?.strides[0] ?? 0,
                this.state,
                this.blocks,
                sink,
                this.recording,
                base,
            );
        } finally {
            this.flush();
        }
    }

    // DirectX 8's vertex input: an FVF, its point size included, or a declaration
    private vertexInput() {
        const handle = this.vertexShader;
        return handle & 1 ? (this.declarations.get(handle) ?? null) : fvfInput(handle, true);
    }

    // The vertices `from` to `to` of a source, read once per call and range. Only the range itself: the runtime's
    // draws of user memory vertices follow each other through its vertex buffer, merging their ranges would copy all
    // vertices before a draw again for each draw.
    private vertices(source: Source, from: number, to: number) {
        const key = `${source.handle}:${source.stride}`;
        const cached = this.loaded.get(key);
        if (cached && cached.from <= from && cached.to >= to) return cached.firstWord;
        const stride = source.stride;
        let data;
        if (source.handle === null) {
            data = this.loadVertices(from * stride, (to - from) * stride);
        } else {
            const buffer = this.surface(source.handle);
            data = buffer ? this.surfaces.readRange(buffer, from * stride, (to - from) * stride) : null;
        }
        if (!data) return null;
        // Whole words, the shader addresses bytes from the vertex buffer's first word
        const words = Math.ceil(data.length / 4);
        const at = this.vertexWords.reserve(words);
        if (words) this.vertexWords.data[at + words - 1] = 0;
        new Uint8Array(this.vertexWords.data.buffer).set(data, at * 4);
        const firstWord = (at - (from * stride) / 4) >>> 0;
        this.loaded.set(key, { from, to, firstWord });
        return firstWord;
    }

    // The stride of each stream: SETSTREAMSOURCE's, else what the input's elements span
    private strides(input: VertexInput) {
        return input.strides.map((stride, i) => this.streams[i]?.stride || stride);
    }

    // The batch words where each stream of an input starts, null when one can't be read
    private streamWords(input: VertexInput, sources: (Source | null)[], strides: number[], indices: Uint32Array) {
        let [from, to] = [Infinity, 0];
        for (const index of indices) [from, to] = [Math.min(from, index), Math.max(to, index + 1)];
        if (!indices.length) return null;
        const firstWords: number[] = [];
        for (const element of input.elements) {
            if (!element || firstWords[element.stream] !== undefined) continue;
            const source = sources[element.stream];
            if (!source) return null;
            const stride = strides[element.stream];
            const firstWord = this.vertices({ handle: source.handle, stride }, from, to);
            if (firstWord === null) return null;
            firstWords[element.stream] = firstWord;
        }
        return firstWords;
    }

    // DirectX 7's primitives over the call's vertices, or over vertices inline in the commands
    private legacyPrimitives(kind: Kind, indices: Uint32Array, immediate: Uint8Array | null) {
        const input = this.legacy;
        if (!input) return;
        this.makeRoom();
        let firstWords;
        if (immediate) {
            const at = this.vertexWords.reserve(immediate.length >> 2);
            this.vertexWords.data.set(
                new Uint32Array(immediate.buffer, immediate.byteOffset, immediate.length >> 2),
                at,
            );
            firstWords = [at];
        } else {
            firstWords = this.streamWords(input, [{ handle: null, stride: input.strides[0] }], input.strides, indices);
        }
        if (firstWords) this.primitives(kind, indices, input, firstWords, input.strides);
    }

    // D3DHAL_DP2DRAWPRIMITIVE(2): vertices from the first one on, by index or byte offset of stream 0
    private draw(type: number, start: number, count: number, bytes: boolean, edges?: number) {
        const input = this.vertexInput();
        if (!input) return;
        this.makeRoom();
        const strides = this.strides(input);
        const first = bytes ? Math.floor(start / (strides[0] || 1)) : start;
        this.scratch.reset();
        const wireframe = edges !== undefined && this.state.rs[RS.FILLMODE] === FILL.WIREFRAME;
        if (wireframe) fanEdges(count, edges, first, this.scratch);
        const kind = wireframe ? 'line' : primitives(type, count, (i) => first + i, this.scratch);
        const indices = this.scratch.view().slice();
        const firstWords = kind && this.streamWords(input, this.streams, strides, indices);
        if (kind && firstWords) this.primitives(kind, indices, input, firstWords, strides);
    }

    // D3DHAL_DP2DRAWINDEXEDPRIMITIVE(2): 16 or 32 bit indices from the index buffer plus the base vertex
    private drawIndexed(type: number, base: number, start: number, count: number, bytes: boolean) {
        const input = this.vertexInput();
        const buffer = this.indices && this.surface(this.indices.handle);
        if (!input || !buffer || !this.indices) return;
        this.makeRoom();
        const stride = this.indices.stride === 4 ? 4 : 2;
        const vertices = [count, count * 2, count + 1, count * 3, count + 2, count + 2][type - 1] ?? 0;
        const data = this.surfaces.readRange(buffer, bytes ? start : start * stride, vertices * stride);
        if (!data) return;
        const view = new DataView(data.buffer, data.byteOffset, data.length);
        const strides = this.strides(input);
        const baseVertex = bytes ? Math.floor(base / (strides[0] || 1)) : base;
        const index = (i: number) =>
            (stride === 4 ? view.getUint32(i * 4, true) : view.getUint16(i * 2, true)) + baseVertex;
        this.scratch.reset();
        const kind = primitives(type, count, index, this.scratch);
        const indices = this.scratch.view().slice();
        const firstWords = kind && this.streamWords(input, this.streams, strides, indices);
        if (kind && firstWords) this.primitives(kind, indices, input, firstWords, strides);
    }

    // Renders a full batch before a draw adds to it
    private makeRoom() {
        if (this.vertexWords.length > BATCH_WORDS || this.indexWords.length > BATCH_WORDS) this.flush();
    }

    private pass() {
        const target = this.surface(this.target);
        if (!target || !(target.flags & GPU_D3D_RENDER_TARGET)) return null;
        const zbuffer = this.zbuffer ? this.surface(this.zbuffer) : null;
        const last = this.passes.at(-1);
        if (last && last.target === target && last.zbuffer === zbuffer) return last;
        const pass = { target, zbuffer, items: [] };
        this.passes.push(pass);
        return pass;
    }

    // The viewport in the render target, clamped to it
    private viewport(target: Surface): [number, number, number, number] {
        const [x, y, w, h] = this.state.viewport ?? [0, 0, target.width, target.height];
        const left = Math.min(Math.max(x, 0), target.width);
        const top = Math.min(Math.max(y, 0), target.height);
        return [
            left,
            top,
            Math.max(0, Math.min(w, target.width - left)),
            Math.max(0, Math.min(h, target.height - top)),
        ];
    }

    private primitives(kind: Kind, indices: Uint32Array, input: VertexInput, firstWords: number[], strides: number[]) {
        const pass = this.pass();
        if (!pass) return;
        const state = this.state;
        // Fill modes as lines or points of the triangles
        const fill = state.rs[RS.FILLMODE];
        if (kind === 'triangle' && fill === FILL.WIREFRAME) {
            const edges = new Uint32Array((indices.length / 3) * 6);
            for (let i = 0; i < indices.length / 3; i++) {
                const [a, b, c] = indices.subarray(i * 3, i * 3 + 3);
                edges.set([a, b, b, c, c, a], i * 6);
            }
            [kind, indices] = ['line', edges];
        } else if (kind === 'triangle' && fill === FILL.POINT) {
            kind = 'point';
        }
        const streams = firstWords.join(',');
        const firstIndex = this.indexWords.reserve(indices.length);
        this.indexWords.data.set(indices, firstIndex);

        const last = pass.items.at(-1);
        if (
            last?.type === 'draw' &&
            last.version === state.version &&
            last.pipeline.kind === kind &&
            last.streams === streams
        ) {
            last.indexCount += indices.length;
            return;
        }
        this.backend.draws++;
        const target = pass.target;
        const [vx, vy, vw, vh] = this.viewport(target);
        if (vw === 0 || vh === 0) return;
        const textures: (Surface | null)[] = [];
        const stageTextures: StageTexture[] = [];
        const samplers: SamplerState[] = [];
        for (let i = 0; i < STAGES; i++) {
            let texture = this.surface(state.stage(i, TSS.TEXTUREMAP));
            // A surface can't be sampled while it is the render target
            const cube = texture !== null && (texture.flags & GPU_D3D_CUBE) !== 0;
            if (texture === target || (texture && !(texture.flags & GPU_D3D_TEXTURE))) texture = null;
            textures.push(texture);
            stageTextures.push({
                present: texture !== null,
                alpha: texture !== null && (hasAlpha(texture.format) || texture.paletteAlpha),
                keyed: texture?.colorKey !== null && texture !== null,
                cube: texture !== null && cube,
                rgba: texture !== null && texture.gpuFormat(this.backend.compressed) !== 'bgra8unorm',
            });
            samplers.push(this.sampler(i, texture));
        }
        const uniform = this.uniformWords.reserve(UNIFORM_BYTES / 4);
        const transformed = input.transformed;
        const frame = {
            width: target.width,
            height: target.height,
            viewport: [vx, vy, vw, vh] as [number, number, number, number],
        };
        const [floats, words] = [this.uniformWords.floats, this.uniformWords.data];
        const wrap = fillUniforms(
            floats,
            words,
            uniform,
            state,
            input,
            firstWords,
            strides,
            stageTextures,
            frame,
            kind,
            firstIndex,
        );
        const [zmin, zmax] = transformed ? [0, 1] : state.zrange;
        pass.items.push({
            type: 'draw',
            version: state.version,
            streams,
            pipeline: this.pipelineState(kind, target, pass.zbuffer),
            flat: state.rs[RS.SHADEMODE] === SHADE.FLAT,
            colorKey:
                state.rs[RS.COLORKEYENABLE] && stageTextures[0].keyed ? (stageTextures[0].cube ? 'cube' : '2d') : null,
            clipPlanes: transformed ? 0 : state.rs[RS.CLIPPLANEENABLE] & 0x3f,
            wrap,
            uniform,
            textures,
            samplers,
            firstIndex,
            indexCount: indices.length,
            viewport: transformed
                ? [0, 0, target.width, target.height, 0, 1]
                : [vx, vy, vw, vh, Math.min(Math.max(zmin, 0), 1), Math.min(Math.max(zmax, 0), 1)],
            scissor: [vx, vy, vw, vh],
            stencilRef: state.rs[RS.STENCILREF] & 255,
        });
    }

    private sampler(stage: number, texture: Surface | null): SamplerState {
        const s = (state: number) => this.state.stage(stage, state);
        // The filters as D3DTEXF values: NONE 0, POINT 1, LINEAR 2 and ANISOTROPIC 3. DirectX 7 numbers its D3DTFG
        // magnification filters POINT 1, LINEAR 2, the cubics 3 and 4, ANISOTROPIC 5 and its D3DTFP mip filters
        // from NONE 1, its D3DTFN minification filters are the same.
        const dx7 = this.runtime < RUNTIME_DX8;
        const magFilter = s(TSS.MAGFILTER);
        const magnify = dx7 ? (magFilter === 5 ? 3 : Math.min(magFilter, 2)) : magFilter;
        const minify = s(TSS.MINFILTER);
        const mip = dx7 ? s(TSS.MIPFILTER) - 1 : s(TSS.MIPFILTER);
        // WebGPU wants every filter linear for anisotropic filtering
        const anisotropic = minify === 3 || magnify === 3;
        const mag = !anisotropic && magnify <= 1 ? 'nearest' : 'linear';
        const min = !anisotropic && minify <= 1 ? 'nearest' : 'linear';
        const levels = texture?.mipLevels ?? 1;
        const base = Math.min(s(TSS.MAXMIPLEVEL), levels - 1);
        const wrap = textureWrap(this.state, stage);
        const descriptor: GPUSamplerDescriptor = {
            addressModeU: wrap & 1 ? 'repeat' : ADDRESS[Math.min(Math.max(s(TSS.ADDRESSU), 1), 5) - 1],
            addressModeV: wrap & 2 ? 'repeat' : ADDRESS[Math.min(Math.max(s(TSS.ADDRESSV), 1), 5) - 1],
            addressModeW: wrap & 4 ? 'repeat' : ADDRESS[Math.min(Math.max(s(TSS.ADDRESSW) || 1, 1), 5) - 1],
            magFilter: mag,
            minFilter: min,
            mipmapFilter: anisotropic || mip >= 2 ? 'linear' : 'nearest',
            lodMinClamp: base,
            // Without a mip filter only the base level
            lodMaxClamp: mip <= 0 ? base : 32,
            maxAnisotropy: anisotropic ? Math.min(Math.max(s(TSS.MAXANISOTROPY), 1), 16) : 1,
        };
        return { key: JSON.stringify(descriptor), descriptor };
    }

    private depthStencil(kind: Kind, zbuffer: Surface | null): GPUDepthStencilState | undefined {
        if (!zbuffer) return undefined;
        const rs = this.state.rs;
        const format = zbuffer.gpuFormat(false);
        const enabled = rs[RS.ZENABLE] !== 0;
        const face: GPUStencilFaceState =
            rs[RS.STENCILENABLE] && hasStencil(zbuffer.format)
                ? {
                      compare: COMPARE[Math.min(Math.max(rs[RS.STENCILFUNC], 1), 8) - 1],
                      failOp: STENCIL[Math.min(Math.max(rs[RS.STENCILFAIL], 1), 8) - 1],
                      depthFailOp: STENCIL[Math.min(Math.max(rs[RS.STENCILZFAIL], 1), 8) - 1],
                      passOp: STENCIL[Math.min(Math.max(rs[RS.STENCILPASS], 1), 8) - 1],
                  }
                : {};
        const stencil = rs[RS.STENCILENABLE] && hasStencil(zbuffer.format);
        // WebGPU has no depth bias for lines
        const zbias = kind === 'line' ? 0 : rs[RS.ZBIAS] & 31;
        return {
            format,
            depthWriteEnabled: enabled && rs[RS.ZWRITEENABLE] !== 0,
            depthCompare: enabled ? COMPARE[Math.min(Math.max(rs[RS.ZFUNC], 1), 8) - 1] : 'always',
            stencilFront: face,
            stencilBack: face,
            stencilReadMask: stencil ? rs[RS.STENCILMASK] & 255 : 0xff,
            stencilWriteMask: stencil ? rs[RS.STENCILWRITEMASK] & 255 : 0,
            // ZBIAS 0-16, higher is closer
            depthBias: -zbias * 4,
            depthBiasSlopeScale: -zbias * 0.5,
        };
    }

    private pipelineState(kind: Kind, target: Surface, zbuffer: Surface | null): PipelineState {
        const rs = this.state.rs;
        // Render targets without alpha keep the alpha of 1 that clears give them, so DESTALPHA reads as opaque
        const alpha = hasAlpha(target.format);
        let blend: GPUBlendState | undefined;
        if (rs[RS.ALPHABLENDENABLE]) {
            let [src, dst] = [rs[RS.SRCBLEND], rs[RS.DESTBLEND]];
            // BOTHSRCALPHA and BOTHINVSRCALPHA set both factors
            if (src === 12) [src, dst] = [5, 6];
            else if (src === 13) [src, dst] = [6, 5];
            const factor = (value: number) => BLEND[Math.min(Math.max(value, 1), 11) - 1];
            const operation = BLEND_OP[Math.min(Math.max(rs[RS.BLENDOP], 1), 5) - 1];
            // MIN and MAX ignore the factors, WebGPU wants them one
            const minMax = operation === 'min' || operation === 'max';
            const component = {
                srcFactor: minMax ? 'one' : factor(src),
                dstFactor: minMax ? 'one' : factor(dst),
                operation,
            } as GPUBlendComponent;
            blend = { color: component, alpha: component };
        }
        // D3DRS_COLORWRITEENABLE has WebGPU's bits
        const writeMask =
            rs[RS.COLORWRITEENABLE] & (alpha ? ColorWrite.ALL : ColorWrite.RED | ColorWrite.GREEN | ColorWrite.BLUE);
        // Direct3D culls by the winding on the screen, CCW by default, which is the opposite of WebGPU's winding
        const cull = rs[RS.CULLMODE];
        const cullMode: GPUCullMode = kind !== 'triangle' || cull === CULL.NONE ? 'none' : 'back';
        // Points are quads, which the vertex shader spans
        const frontFace: GPUFrontFace = cull === CULL.CW ? 'ccw' : 'cw';
        const depthStencil = this.depthStencil(kind, zbuffer);
        const key = JSON.stringify([kind, blend, cullMode, frontFace, depthStencil, writeMask]);
        return { key, kind, blend, cullMode, frontFace, depthStencil, writeMask };
    }

    // D3DHAL_DP2CLEAR and Clear2: rectangles of the render target, clipped to the viewport
    clear(flags: number, value: number, depth: number, stencil: number, rects: Rect[]) {
        const pass = this.pass();
        if (!pass) return;
        const zbuffer = pass.zbuffer;
        const [vx, vy, vw, vh] = this.viewport(pass.target);
        const clipped = (rects.length ? rects : [{ left: vx, top: vy, right: vx + vw, bottom: vy + vh }])
            .map((r): [number, number, number, number] => {
                const [left, top] = [Math.max(r.left, vx), Math.max(r.top, vy)];
                const [right, bottom] = [Math.min(r.right, vx + vw), Math.min(r.bottom, vy + vh)];
                return [left, top, right - left, bottom - top];
            })
            .filter(([, , w, h]) => w > 0 && h > 0);
        const z = zbuffer && flags & D3DCLEAR.ZBUFFER;
        const s = zbuffer && flags & D3DCLEAR.STENCIL && hasStencil(zbuffer.format);
        if (!clipped.length || !(flags & D3DCLEAR.TARGET || z || s)) return;
        const uniform = this.uniformWords.reserve(UNIFORM_BYTES / 4);
        const floats = this.uniformWords.floats;
        const [r, g, b, a] = color(value);
        const rgba: [number, number, number, number] = [r, g, b, hasAlpha(pass.target.format) ? a : 1];
        floats.set([...rgba, depth, 0, 0, 0], uniform);
        const face: GPUStencilFaceState = s ? { compare: 'always', passOp: 'replace' } : {};
        const depthStencil: GPUDepthStencilState | undefined = zbuffer
            ? {
                  format: zbuffer.gpuFormat(false),
                  depthWriteEnabled: !!z,
                  depthCompare: 'always',
                  stencilFront: face,
                  stencilBack: face,
                  stencilWriteMask: s ? 0xff : 0,
              }
            : undefined;
        const writeMask = flags & D3DCLEAR.TARGET ? ColorWrite.ALL : 0;
        pass.items.push({
            type: 'clear',
            key: JSON.stringify(['clear', writeMask, depthStencil]),
            uniform,
            rects: clipped,
            color: rgba,
            depth,
            stencil: stencil & 255,
            writeMask,
            depthStencil,
        });
    }

    // D3DHAL_DP2TEXBLT: copies the levels of a texture rectangle in memory, the GPU copy uploads at its next use. The
    // source can have larger levels than the destination, the levels of the same size pair up.
    private texBlt(dstHandle: number, srcHandle: number, x: number, y: number, rect: Rect) {
        const dst = this.surface(dstHandle);
        const src = this.surface(srcHandle);
        if (!dst || !src || dst.format !== src.format || !dst.vram) return;
        const vram = this.surfaces.cpu.devices.vga.svga_memory;
        const skip = Math.max(0, src.mips - dst.mips);
        for (let face = 0; face < Math.min(dst.faces, src.faces); face++) {
            for (let i = 0; i < Math.min(dst.mips, src.mips - skip); i++) {
                const [d, s] = [dst.levels[face * dst.mips + i], src.levels[face * src.mips + skip + i]];
                const data = this.surfaces.read(src, s);
                if (!data) continue;
                if (isDxt(src.format)) {
                    // Whole levels, blocks are linear
                    const bytes = Math.min(
                        spanBytes(src.format, s.width, s.height, s.pitch),
                        spanBytes(dst.format, d.width, d.height, d.pitch),
                    );
                    vram.set(data.subarray(0, bytes), d.address);
                    continue;
                }
                const size = bytesPerPixel(src.format);
                const shift = skip + i;
                const [left, top] = [rect.left >> shift, rect.top >> shift];
                const [dx, dy] = [x >> i, y >> i];
                const width = Math.min((rect.right - rect.left) >> shift || 1, s.width - left, d.width - dx);
                const height = Math.min((rect.bottom - rect.top) >> shift || 1, s.height - top, d.height - dy);
                for (let row = 0; row < height; row++) {
                    const from = (top + row) * s.pitch + left * size;
                    vram.set(data.subarray(from, from + width * size), d.address + (dy + row) * d.pitch + dx * size);
                }
            }
        }
        dst.cpuNewer = true;
        dst.gpuNewer = false;
    }

    // D3DHAL_DP2BUFFERBLT: bytes from one buffer into another
    private bufferBlt(dstHandle: number, srcHandle: number, offset: number, srcOffset: number, size: number) {
        const [dst, src] = [this.surface(dstHandle), this.surface(srcHandle)];
        const data = dst && src && this.surfaces.readRange(src, srcOffset, size);
        if (!dst || !data) return;
        const address = dst.levels[0].address + offset;
        if (dst.vram) this.surfaces.cpu.devices.vga.svga_memory.set(data, address);
        else writeLinear(this.surfaces.cpu, address, data);
        dst.cpuNewer = true;
    }

    // Renders the batch's passes
    flush() {
        const passes = this.passes;
        this.passes = [];
        if (passes.length) {
            const [uniforms, vertices, indices] = [this.uniformWords.view, this.vertexWords.view, this.indexWords.view];
            this.backend.render({ passes, uniforms, vertices, indices }, this.surfaces);
            for (const pass of passes) {
                pass.target.gpuNewer = true;
                pass.target.gpuRevision++;
                pass.target.cpuNewer = false;
            }
        }
        this.reset();
    }

    private reset() {
        this.vertexWords.length = 0;
        this.indexWords.length = 0;
        this.uniformWords.length = 0;
        this.loaded.clear();
    }
}
