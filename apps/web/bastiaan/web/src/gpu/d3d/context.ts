/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// A Direct3D context: its state, and the draws of one DrawPrimitives2 call batched into render passes on WebGPU.
// The shader is the same for every draw, the pipelines differ in the fixed function state WebGPU bakes in.

import { writeLinear } from '../../guest-memory.ts';
import { GPU_D3D_CUBE, GPU_D3D_RENDER_TARGET, GPU_D3D_TEXTURE } from '../protocol.ts';
import { decode as decodeDp2, Indices, primitives, type Kind, type Rect, type Sink, type StateBlocks } from './dp2.ts';
import { bytesPerPixel, hasAlpha, hasStencil, isDxt, spanBytes } from './formats.ts';
import {
    CUBE_STAGES,
    declarationInput,
    fillUniforms,
    fvfInput,
    MAX_STREAMS,
    SHADER,
    UNIFORM_BYTES,
    type StageTexture,
    type VertexInput,
} from './shaders.ts';
import { color, CULL, FILL, RS, STAGES, State, TSS } from './state.ts';
import { Surface, Surfaces } from './surfaces.ts';
import { BufferUsage, ColorWrite, ShaderStage, TextureUsage } from './webgpu.ts';

const CLEAR_SHADER = /* wgsl */ `
struct Clear { color: vec4f, depth: vec4f }
@group(0) @binding(0) var<uniform> c: Clear;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let xy = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4f(xy, c.depth.x, 1.0);
}
@fragment fn fs() -> @location(0) vec4f { return c.color; }
`;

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
// A start vertex plus a 16 bit index
const MAX_VERTICES = 0x20000;

// The WebGPU objects every context shares
export class Renderer {
    device: GPUDevice;
    module: GPUShaderModule;
    clearModule: GPUShaderModule;
    drawLayout: GPUPipelineLayout;
    clearLayout: GPUPipelineLayout;
    group0: GPUBindGroupLayout;
    textureGroup: GPUBindGroupLayout;
    clearGroup: GPUBindGroupLayout;
    pipelines = new Map<string, GPURenderPipeline>();
    samplers = new Map<string, GPUSampler>();
    white: GPUTexture;
    whiteCube: GPUTexture;
    uniforms: GPUBuffer | null = null;
    vertices: GPUBuffer | null = null;
    indices: GPUBuffer | null = null;
    draws = 0;

    constructor(device: GPUDevice) {
        this.device = device;
        this.module = device.createShaderModule({ code: SHADER });
        this.clearModule = device.createShaderModule({ code: CLEAR_SHADER });
        this.group0 = device.createBindGroupLayout({
            entries: [
                {
                    binding: 0,
                    visibility: ShaderStage.VERTEX | ShaderStage.FRAGMENT,
                    buffer: { type: 'uniform', hasDynamicOffset: true },
                },
                { binding: 1, visibility: ShaderStage.VERTEX, buffer: { type: 'read-only-storage' } },
                { binding: 2, visibility: ShaderStage.VERTEX, buffer: { type: 'read-only-storage' } },
            ],
        });
        // A texture and sampler per stage, then the cube maps of the first stages
        this.textureGroup = device.createBindGroupLayout({
            entries: [
                ...Array.from({ length: STAGES * 2 }, (_, i): GPUBindGroupLayoutEntry =>
                    i & 1
                        ? { binding: i, visibility: ShaderStage.FRAGMENT, sampler: {} }
                        : { binding: i, visibility: ShaderStage.FRAGMENT, texture: {} },
                ),
                ...Array.from({ length: CUBE_STAGES }, (_, i): GPUBindGroupLayoutEntry => ({
                    binding: STAGES * 2 + i,
                    visibility: ShaderStage.FRAGMENT,
                    texture: { viewDimension: 'cube' },
                })),
            ],
        });
        this.clearGroup = device.createBindGroupLayout({
            entries: [
                {
                    binding: 0,
                    visibility: ShaderStage.VERTEX | ShaderStage.FRAGMENT,
                    buffer: { type: 'uniform', hasDynamicOffset: true },
                },
            ],
        });
        this.drawLayout = device.createPipelineLayout({ bindGroupLayouts: [this.group0, this.textureGroup] });
        this.clearLayout = device.createPipelineLayout({ bindGroupLayouts: [this.clearGroup] });
        this.white = device.createTexture({
            size: [1, 1],
            format: 'bgra8unorm',
            usage: TextureUsage.TEXTURE_BINDING | TextureUsage.COPY_DST,
        });
        device.queue.writeTexture({ texture: this.white }, new Uint8Array([255, 255, 255, 255]), {}, [1, 1]);
        this.whiteCube = device.createTexture({
            size: [1, 1, 6],
            format: 'bgra8unorm',
            usage: TextureUsage.TEXTURE_BINDING | TextureUsage.COPY_DST,
        });
        device.queue.writeTexture(
            { texture: this.whiteCube },
            new Uint8Array(24).fill(255),
            { bytesPerRow: 4, rowsPerImage: 1 },
            [1, 1, 6],
        );
    }

    // A buffer of at least `size` bytes, grown by doubling
    buffer(current: GPUBuffer | null, size: number, usage: number) {
        if (current && current.size >= size) return current;
        current?.destroy();
        let grown = current ? current.size : 1 << 16;
        while (grown < size) grown *= 2;
        return this.device.createBuffer({ size: grown, usage: usage | BufferUsage.COPY_DST });
    }

    sampler(key: string, descriptor: GPUSamplerDescriptor) {
        let sampler = this.samplers.get(key);
        if (!sampler) this.samplers.set(key, (sampler = this.device.createSampler(descriptor)));
        return sampler;
    }

    pipeline(key: string, create: () => GPURenderPipelineDescriptor) {
        let pipeline = this.pipelines.get(key);
        if (!pipeline) this.pipelines.set(key, (pipeline = this.device.createRenderPipeline(create())));
        return pipeline;
    }
}

interface Draw {
    type: 'draw';
    version: number;
    kind: Kind;
    streams: string;
    pipeline: GPURenderPipeline;
    uniform: number;
    textures: (Surface | null)[];
    samplers: GPUSampler[];
    firstIndex: number;
    indexCount: number;
    viewport: [number, number, number, number, number, number];
    scissor: [number, number, number, number];
    stencilRef: number;
}

interface Clear {
    type: 'clear';
    pipeline: GPURenderPipeline;
    uniform: number;
    rects: [number, number, number, number][];
    stencil: number;
}

interface Pass {
    target: Surface;
    zbuffer: Surface | null;
    items: (Draw | Clear)[];
}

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
}

// Where a stream's vertices come from: a vertex buffer surface, or the call's own vertices
type Source = { handle: number; stride: number } | { handle: null; stride: number };

export class Context {
    id: number;
    local: number;
    pid: number;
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
    private renderer: Renderer;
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

    constructor(id: number, local: number, pid: number, renderer: Renderer, surfaces: Surfaces) {
        this.id = id;
        this.local = local;
        this.pid = pid;
        this.renderer = renderer;
        this.surfaces = surfaces;
    }

    surface(handle: number) {
        return this.surfaces.find(this.local, handle)?.surface ?? null;
    }

    // What a saved session keeps of the context, its GPU objects come back on their own
    snapshot() {
        const { id, local, pid, target, zbuffer, blocks, recording, vertexShader, declarations, streams, indices } =
            this;
        const plain = {
            id,
            local,
            pid,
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

    static from(snapshot: ReturnType<Context['snapshot']>, renderer: Renderer, surfaces: Surfaces) {
        const context = new Context(snapshot.id, snapshot.local, snapshot.pid, renderer, surfaces);
        Object.assign(context, {
            ...snapshot,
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
            setPalette: (palette, _flags, surface) => {
                const found = this.surface(surface);
                if (found) {
                    found.palette = palette;
                    found.cpuNewer = true;
                }
            },
            updatePalette: (palette, start, entries) => {
                this.flush();
                const key = `${this.local}:${palette}`;
                let table = this.surfaces.palettes.get(key);
                if (!table) this.surfaces.palettes.set(key, (table = new Uint8Array(256 * 4)));
                // PALETTEENTRY is red, green, blue, flags; the table is BGRA
                for (let i = 0; i < entries.length / 4 && start + i < 256; i++)
                    table.set([entries[i * 4 + 2], entries[i * 4 + 1], entries[i * 4], 255], (start + i) * 4);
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
            draw: (type, start, count, bytes) => this.draw(type, start, count, bytes),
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

    // The vertices `from` to `to` of a source, read once per call and range
    private vertices(source: Source, from: number, to: number) {
        const key = `${source.handle}:${source.stride}`;
        const cached = this.loaded.get(key);
        if (cached && cached.from <= from && cached.to >= to) return cached.firstWord;
        if (cached) [from, to] = [Math.min(from, cached.from), Math.max(to, cached.to)];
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
        const padded = new Uint8Array(words * 4);
        padded.set(data);
        this.vertexWords.data.set(new Uint32Array(padded.buffer), at);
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
    private draw(type: number, start: number, count: number, bytes: boolean) {
        const input = this.vertexInput();
        if (!input) return;
        const strides = this.strides(input);
        const first = bytes ? Math.floor(start / (strides[0] || 1)) : start;
        this.scratch.reset();
        const kind = primitives(type, count, (i) => first + i, this.scratch);
        const indices = this.scratch.view().slice();
        const firstWords = kind && this.streamWords(input, this.streams, strides, indices);
        if (kind && firstWords) this.primitives(kind, indices, input, firstWords, strides);
    }

    // D3DHAL_DP2DRAWINDEXEDPRIMITIVE(2): 16 or 32 bit indices from the index buffer plus the base vertex
    private drawIndexed(type: number, base: number, start: number, count: number, bytes: boolean) {
        const input = this.vertexInput();
        const buffer = this.indices && this.surface(this.indices.handle);
        if (!input || !buffer || !this.indices) return;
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
        if (last?.type === 'draw' && last.version === state.version && last.kind === kind && last.streams === streams) {
            last.indexCount += indices.length;
            return;
        }
        this.renderer.draws++;
        const target = pass.target;
        const [vx, vy, vw, vh] = this.viewport(target);
        if (vw === 0 || vh === 0) return;
        const textures: (Surface | null)[] = [];
        const stageTextures: StageTexture[] = [];
        const samplers: GPUSampler[] = [];
        for (let i = 0; i < STAGES; i++) {
            let texture = this.surface(state.stage(i, TSS.TEXTUREMAP));
            // A surface can't be sampled while it is the render target, cube maps only on the first stages
            const cube = texture !== null && (texture.flags & GPU_D3D_CUBE) !== 0;
            if (texture === target || (texture && !(texture.flags & GPU_D3D_TEXTURE)) || (cube && i >= CUBE_STAGES))
                texture = null;
            textures.push(texture);
            stageTextures.push({
                present: texture !== null,
                alpha: texture ? hasAlpha(texture.format) || texture.colorKey !== null : false,
                keyed: texture?.colorKey !== null && texture !== null,
                cube: texture !== null && cube,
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
        fillUniforms(
            floats,
            words,
            uniform,
            state,
            input,
            firstWords,
            strides,
            stageTextures,
            frame,
            kind === 'point',
            firstIndex,
        );
        const [zmin, zmax] = transformed ? [0, 1] : state.zrange;
        pass.items.push({
            type: 'draw',
            version: state.version,
            kind,
            streams,
            pipeline: this.drawPipeline(kind, target, pass.zbuffer),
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

    private sampler(stage: number, texture: Surface | null) {
        const s = (state: number) => this.state.stage(stage, state);
        // D3DTFN_ANISOTROPIC or D3DTFG_ANISOTROPIC, WebGPU wants every filter linear for it
        const anisotropic = s(TSS.MINFILTER) === 3 || s(TSS.MAGFILTER) === 5;
        const mag = !anisotropic && s(TSS.MAGFILTER) === 1 ? 'nearest' : 'linear';
        const min = !anisotropic && s(TSS.MINFILTER) === 1 ? 'nearest' : 'linear';
        const mip = s(TSS.MIPFILTER);
        const levels = texture ? (texture.texture?.mipLevelCount ?? texture.levels.length) : 1;
        const base = Math.min(s(TSS.MAXMIPLEVEL), levels - 1);
        const descriptor: GPUSamplerDescriptor = {
            addressModeU: ADDRESS[Math.min(Math.max(s(TSS.ADDRESSU), 1), 5) - 1],
            addressModeV: ADDRESS[Math.min(Math.max(s(TSS.ADDRESSV), 1), 5) - 1],
            addressModeW: ADDRESS[Math.min(Math.max(s(TSS.ADDRESSW) || 1, 1), 5) - 1],
            magFilter: mag,
            minFilter: min,
            mipmapFilter: anisotropic || mip === 3 ? 'linear' : 'nearest',
            lodMinClamp: base,
            // Without a mip filter only the base level
            lodMaxClamp: mip <= 1 ? base : 32,
            maxAnisotropy: anisotropic ? Math.min(Math.max(s(TSS.MAXANISOTROPY), 1), 16) : 1,
        };
        return this.renderer.sampler(JSON.stringify(descriptor), descriptor);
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

    private drawPipeline(kind: Kind, target: Surface, zbuffer: Surface | null) {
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
        return this.renderer.pipeline(key, () => ({
            layout: this.renderer.drawLayout,
            vertex: { module: this.renderer.module, entryPoint: 'vs' },
            fragment: {
                module: this.renderer.module,
                entryPoint: 'fs',
                targets: [{ format: 'bgra8unorm', blend, writeMask }],
            },
            primitive: { topology: kind === 'line' ? 'line-list' : 'triangle-list', cullMode, frontFace },
            depthStencil,
        }));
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
        floats.set([r, g, b, hasAlpha(pass.target.format) ? a : 1, depth, 0, 0, 0], uniform);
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
        const key = JSON.stringify(['clear', writeMask, depthStencil]);
        const pipeline = this.renderer.pipeline(key, () => ({
            layout: this.renderer.clearLayout,
            vertex: { module: this.renderer.clearModule, entryPoint: 'vs' },
            fragment: {
                module: this.renderer.clearModule,
                entryPoint: 'fs',
                targets: [{ format: 'bgra8unorm', writeMask }],
            },
            primitive: { topology: 'triangle-list' },
            depthStencil,
        }));
        pass.items.push({ type: 'clear', pipeline, uniform, rects: clipped, stencil: stencil & 255 });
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

    // Encodes the batch's passes and submits them
    flush() {
        const passes = this.passes;
        this.passes = [];
        if (!passes.length) return this.reset();
        const renderer = this.renderer;
        const device = renderer.device;
        // The GPU copies of everything the passes use, uploaded where the CPU wrote last
        const textureViews = new Map<Surface, GPUTextureView>();
        const view = (surface: Surface) => {
            let found = textureViews.get(surface);
            if (!found) {
                const texture = this.surfaces.gpuTexture(surface);
                if (!texture) return null;
                found = texture.createView({ dimension: surface.flags & GPU_D3D_CUBE ? 'cube' : '2d' });
                textureViews.set(surface, found);
            }
            return found;
        };
        renderer.uniforms = renderer.buffer(renderer.uniforms, this.uniformWords.length * 4, BufferUsage.UNIFORM);
        renderer.vertices = renderer.buffer(
            renderer.vertices,
            Math.max(16, this.vertexWords.length * 4),
            BufferUsage.STORAGE,
        );
        renderer.indices = renderer.buffer(
            renderer.indices,
            Math.max(16, this.indexWords.length * 4),
            BufferUsage.INDEX | BufferUsage.STORAGE,
        );
        device.queue.writeBuffer(renderer.uniforms, 0, this.uniformWords.data, 0, this.uniformWords.length);
        device.queue.writeBuffer(renderer.vertices, 0, this.vertexWords.data, 0, Math.max(4, this.vertexWords.length));
        device.queue.writeBuffer(renderer.indices, 0, this.indexWords.data, 0, Math.max(4, this.indexWords.length));
        const group0 = device.createBindGroup({
            layout: renderer.group0,
            entries: [
                { binding: 0, resource: { buffer: renderer.uniforms, size: UNIFORM_BYTES } },
                { binding: 1, resource: { buffer: renderer.vertices } },
                { binding: 2, resource: { buffer: renderer.indices } },
            ],
        });
        const clearGroup = device.createBindGroup({
            layout: renderer.clearGroup,
            entries: [{ binding: 0, resource: { buffer: renderer.uniforms, size: 32 } }],
        });
        const white = renderer.white.createView();
        const whiteCube = renderer.whiteCube.createView({ dimension: 'cube' });
        const encoder = device.createCommandEncoder();
        for (const pass of passes) {
            // Attachments are one level of one layer, the top level of the first face
            const target = this.surfaces
                .gpuTexture(pass.target)
                ?.createView({ dimension: '2d', mipLevelCount: 1, arrayLayerCount: 1 });
            const zbuffer = pass.zbuffer ? this.depthView(pass.zbuffer, pass.target) : null;
            if (!target) continue;
            const render = encoder.beginRenderPass({
                colorAttachments: [{ view: target, loadOp: 'load', storeOp: 'store' }],
                depthStencilAttachment: zbuffer
                    ? {
                          view: zbuffer,
                          depthLoadOp: 'load',
                          depthStoreOp: 'store',
                          ...(hasStencil(pass.zbuffer!.format)
                              ? { stencilLoadOp: 'load', stencilStoreOp: 'store' }
                              : {}),
                      }
                    : undefined,
            });
            render.setIndexBuffer(renderer.indices, 'uint32');
            for (const item of pass.items) {
                if (item.type === 'clear') {
                    render.setPipeline(item.pipeline);
                    render.setBindGroup(0, clearGroup, [item.uniform * 4]);
                    render.setStencilReference(item.stencil);
                    render.setViewport(0, 0, pass.target.width, pass.target.height, 0, 1);
                    for (const [x, y, w, h] of item.rects) {
                        render.setScissorRect(x, y, w, h);
                        render.draw(3);
                    }
                    continue;
                }
                const entries: GPUBindGroupEntry[] = [];
                item.textures.forEach((texture, i) => {
                    const cube = texture !== null && (texture.flags & GPU_D3D_CUBE) !== 0;
                    entries.push({ binding: 2 * i, resource: (!cube && texture && view(texture)) || white });
                    entries.push({ binding: 2 * i + 1, resource: item.samplers[i] });
                    if (i < CUBE_STAGES)
                        entries.push({
                            binding: STAGES * 2 + i,
                            resource: (cube && texture && view(texture)) || whiteCube,
                        });
                });
                render.setPipeline(item.pipeline);
                render.setBindGroup(0, group0, [item.uniform * 4]);
                render.setBindGroup(1, device.createBindGroup({ layout: renderer.textureGroup, entries }));
                render.setViewport(...item.viewport);
                render.setScissorRect(...item.scissor);
                render.setStencilReference(item.stencilRef);
                // Points are quads of six vertices, the shader reads their indices itself
                if (item.kind === 'point') render.draw(item.indexCount * 6);
                else render.drawIndexed(item.indexCount, 1, item.firstIndex);
            }
            render.end();
            pass.target.gpuNewer = true;
            pass.target.cpuNewer = false;
        }
        device.queue.submit([encoder.finish()]);
        this.reset();
    }

    // The Z buffer as an attachment of the render target's size, Direct3D allows a larger one
    private depthTextures = new Map<Surface, GPUTexture>();
    private depthView(zbuffer: Surface, target: Surface) {
        if (zbuffer.width === target.width && zbuffer.height === target.height)
            return this.surfaces.gpuTexture(zbuffer)?.createView() ?? null;
        let texture = this.depthTextures.get(zbuffer);
        if (texture?.width !== target.width || texture.height !== target.height) {
            texture?.destroy();
            texture = this.renderer.device.createTexture({
                size: [target.width, target.height],
                format: zbuffer.gpuFormat(false),
                usage: TextureUsage.RENDER_ATTACHMENT,
            });
            this.depthTextures.set(zbuffer, texture);
        }
        return texture.createView();
    }

    // Drops the depth textures of Z buffers that were destroyed
    prune() {
        for (const [zbuffer, texture] of this.depthTextures)
            if (!this.surfaces.all.has(zbuffer)) {
                texture.destroy();
                this.depthTextures.delete(zbuffer);
            }
    }

    private reset() {
        this.vertexWords.length = 0;
        this.indexWords.length = 0;
        this.uniformWords.length = 0;
        this.loaded.clear();
    }

    destroy() {
        for (const texture of this.depthTextures.values()) texture.destroy();
    }
}
