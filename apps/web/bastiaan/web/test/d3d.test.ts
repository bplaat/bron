/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The parts of the Direct3D host that run without WebGPU: surface formats, vertex inputs, the DrawPrimitives2
// decoder with its state blocks, the fixed function state and the overlap of heap rectangles

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import {
    decode as decodeDp2,
    Dp2Error,
    Indices,
    OP,
    primitives,
    PT,
    type Kind,
    type Rect,
    type Sink,
    type StateBlocks,
} from '../src/gpu/d3d/dp2.ts';
import { decode, encode, spanBytes } from '../src/gpu/d3d/formats.ts';
import { declarationInput, E, fvfInput, T } from '../src/gpu/d3d/shaders.ts';
import { RS, State, TOP, TSS } from '../src/gpu/d3d/state.ts';
import { overlaps } from '../src/gpu/d3d/surfaces.ts';
import {
    GPU_FORMAT_ARGB1555,
    GPU_FORMAT_ARGB4444,
    GPU_FORMAT_DXT1,
    GPU_FORMAT_RGB565,
    GPU_FORMAT_XRGB8888,
} from '../src/gpu/protocol.ts';

// A DrawPrimitives2 command buffer
class Commands {
    bytes: number[] = [];

    u8(value: number) {
        this.bytes.push(value & 255);
        return this;
    }

    u16(value: number) {
        return this.u8(value).u8(value >> 8);
    }

    u32(value: number) {
        return this.u16(value).u16(value >>> 16);
    }

    f32(value: number) {
        for (const byte of new Uint8Array(new Float32Array([value]).buffer)) this.u8(byte);
        return this;
    }

    op(op: number, count: number) {
        return this.u8(op).u8(0).u16(count);
    }

    get data() {
        return new Uint8Array(this.bytes);
    }
}

// A sink that records what the decoder hands on
function recorder() {
    const calls: unknown[][] = [];
    const record =
        (name: string) =>
        (...args: unknown[]) =>
            calls.push([name, ...args.map((arg) => (arg instanceof Uint32Array ? [...arg] : arg))]);
    const sink: Sink = {
        primitives: (kind: Kind, indices: Uint32Array, immediate: Uint8Array | null) =>
            calls.push(['primitives', kind, [...indices], immediate?.length ?? null]),
        clear: (flags: number, color: number, depth: number, stencil: number, rects: Rect[]) =>
            calls.push(['clear', flags, color, depth, stencil, rects]),
        setRenderTarget: record('setRenderTarget'),
        texBlt: record('texBlt'),
        setPalette: record('setPalette'),
        updatePalette: record('updatePalette'),
        createVertexShader: record('createVertexShader'),
        deleteVertexShader: record('deleteVertexShader'),
        setVertexShader: record('setVertexShader'),
        setStreamSource: record('setStreamSource'),
        setIndices: record('setIndices'),
        draw: record('draw'),
        drawIndexed: record('drawIndexed'),
        bufferBlt: record('bufferBlt'),
        dirty: record('dirty'),
    };
    return { calls, sink };
}

function run(commands: Commands, state = new State(), blocks: StateBlocks = new Map(), stride = 16) {
    const { calls, sink } = recorder();
    const result = decodeDp2(commands.data, 1 << 16, stride, state, blocks, sink, { handle: null });
    return { calls, state, result };
}

describe('Direct3D formats', () => {
    test('16 bit pixels expand to BGRA', () => {
        const src = new Uint8Array(new Uint16Array([0xf800, 0x07e0, 0x001f, 0xffff]).buffer);
        assert.deepEqual(
            [...decode(GPU_FORMAT_RGB565, src, 8, 4, 1)],
            [0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255],
        );
        const argb1555 = new Uint8Array(new Uint16Array([0x7c00, 0x8000 | 0x001f]).buffer);
        assert.deepEqual([...decode(GPU_FORMAT_ARGB1555, argb1555, 4, 2, 1)], [0, 0, 255, 0, 255, 0, 0, 255]);
        const argb4444 = new Uint8Array(new Uint16Array([0x8f00]).buffer);
        assert.deepEqual([...decode(GPU_FORMAT_ARGB4444, argb4444, 2, 1, 1)], [0, 0, 255, 136]);
    });

    test('XRGB8888 rows are opaque and the color key makes texels transparent', () => {
        const src = new Uint8Array([1, 2, 3, 0, 4, 5, 6, 0, 99, 99, 99, 99, 7, 8, 9, 0]);
        assert.deepEqual([...decode(GPU_FORMAT_XRGB8888, src, 12, 2, 1)], [1, 2, 3, 255, 4, 5, 6, 255]);
        const keyed = decode(GPU_FORMAT_XRGB8888, src, 12, 2, 1, null, 0x00060504);
        assert.deepEqual([...keyed], [1, 2, 3, 255, 4, 5, 6, 0]);
    });

    test('a DXT1 block decodes its four colors and its transparency', () => {
        // White and black endpoints, the first row of each color, the rest black
        const block = new Uint8Array([0xff, 0xff, 0x00, 0x00, 0b11100100, 0, 0, 0]);
        const pixels = decode(GPU_FORMAT_DXT1, block, 0, 4, 4);
        const row = [...pixels.subarray(0, 16)];
        assert.deepEqual(row, [255, 255, 255, 255, 0, 0, 0, 255, 170, 170, 170, 255, 85, 85, 85, 255]);
        // c0 <= c1 has three colors and transparent black
        const transparent = decode(GPU_FORMAT_DXT1, new Uint8Array([0, 0, 0xff, 0xff, 0b11000000, 0, 0, 0]), 0, 4, 4);
        assert.deepEqual([...transparent.subarray(12, 16)], [0, 0, 0, 0]);
        assert.equal(spanBytes(GPU_FORMAT_DXT1, 8, 8, 0), 32);
    });

    test('rendered pixels encode back into 565', () => {
        const dst = new Uint8Array(4);
        encode(GPU_FORMAT_RGB565, new Uint8Array([255, 0, 0, 255, 0, 255, 0, 255]), 8, 2, 1, dst, 0, 4);
        assert.deepEqual([...new Uint16Array(dst.buffer)], [0x001f, 0x07e0]);
    });
});

describe('Direct3D vertex inputs', () => {
    test('FVFs become elements of stream 0', () => {
        // D3DLVERTEX: XYZ, the reserved dword, diffuse, specular, one texture coordinate set
        const lvertex = fvfInput(0x2 | 0x20 | 0x40 | 0x80 | 0x100)!;
        assert.deepEqual(lvertex.elements[E.POSITION], { stream: 0, offset: 0, type: T.FLOAT3 });
        assert.equal(lvertex.elements[E.PSIZE], null);
        assert.deepEqual(lvertex.elements[E.DIFFUSE], { stream: 0, offset: 16, type: T.D3DCOLOR });
        assert.deepEqual(lvertex.elements[E.TEXCOORD0], { stream: 0, offset: 24, type: T.FLOAT2 });
        assert.equal(lvertex.strides[0], 32);
        // DirectX 8 reads the same bit as the point size
        assert.deepEqual(fvfInput(0x2 | 0x20, true)!.elements[E.PSIZE], { stream: 0, offset: 12, type: T.FLOAT1 });
        // XYZB1 has one blend weight, XYZRHW is pretransformed, texture coordinate sizes come from the high bits
        assert.deepEqual(fvfInput(0x6)!.elements[E.BLENDWEIGHT], { stream: 0, offset: 12, type: T.FLOAT1 });
        assert.equal(fvfInput(0x4)!.transformed, true);
        assert.deepEqual(fvfInput(0x2 | 0x100 | (1 << 16))!.elements[E.TEXCOORD0]?.type, T.FLOAT3);
        // XYZB2 with D3DFVF_LASTBETA_UBYTE4: one weight, then the matrix indices
        const indexed = fvfInput(0x8 | 0x1000 | 0x10)!;
        assert.deepEqual(indexed.elements[E.BLENDWEIGHT], { stream: 0, offset: 12, type: T.FLOAT1 });
        assert.deepEqual(indexed.elements[E.NORMAL], { stream: 0, offset: 20, type: T.FLOAT3 });
    });

    test('declarations spread elements over streams', () => {
        const stream = (n: number) => (1 << 29) | n;
        const reg = (register: number, type: number) => (2 << 29) | (type << 16) | register;
        const skip = (dwords: number) => (2 << 29) | 0x10000000 | (dwords << 16);
        const input = declarationInput(
            new Uint32Array([
                stream(0),
                reg(E.POSITION, T.FLOAT3),
                skip(1),
                reg(E.NORMAL, T.FLOAT3),
                stream(1),
                reg(E.DIFFUSE, T.D3DCOLOR),
                0xffffffff,
            ]),
        )!;
        assert.deepEqual(input.elements[E.NORMAL], { stream: 0, offset: 16, type: T.FLOAT3 });
        assert.deepEqual(input.elements[E.DIFFUSE], { stream: 1, offset: 0, type: T.D3DCOLOR });
        assert.deepEqual(input.strides.slice(0, 2), [28, 4]);
        // Tessellator streams are for patches, which the caps don't claim
        assert.equal(declarationInput(new Uint32Array([(1 << 29) | 0x10000000])), null);
        // Constants carry their data, which isn't tokens
        const constants = (4 << 29) | (1 << 25);
        const withConstants = declarationInput(
            new Uint32Array([stream(0), constants, ...new Array(4).fill(0xffffffff), reg(E.POSITION, T.FLOAT3)]),
        )!;
        assert.deepEqual(withConstants.elements[E.POSITION], { stream: 0, offset: 0, type: T.FLOAT3 });
    });
});

describe('DrawPrimitives2', () => {
    test('primitives keep the winding of strips and turn fans around their first vertex', () => {
        const out = new Indices();
        assert.equal(
            primitives(PT.TRIANGLESTRIP, 2, (i) => i, out),
            'triangle',
        );
        // Each triangle starts with its first vertex, which flat shading takes
        assert.deepEqual([...out.view()], [0, 1, 2, 1, 3, 2]);
        out.reset();
        primitives(PT.TRIANGLEFAN, 2, (i) => i * 10, out);
        assert.deepEqual([...out.view()], [10, 20, 0, 20, 30, 0]);
        out.reset();
        assert.equal(
            primitives(PT.LINESTRIP, 2, (i) => i, out),
            'line',
        );
        assert.deepEqual([...out.view()], [0, 1, 1, 2]);
    });

    test('state changes apply and render states are written back', () => {
        const commands = new Commands()
            .op(OP.RENDERSTATE, 2)
            .u32(RS.LIGHTING)
            .u32(0)
            .u32(RS.FOGSTART)
            .f32(2.5)
            .op(OP.TEXTURESTAGESTATE, 1)
            .u16(1)
            .u16(TSS.COLOROP)
            .u32(TOP.ADD)
            .op(OP.SETTRANSFORM, 1)
            .u32(256);
        for (let i = 0; i < 16; i++) commands.f32(i);
        const { state, result } = run(commands);
        assert.equal(state.rs[RS.LIGHTING], 0);
        assert.equal(state.rsFloat[RS.FOGSTART], 2.5);
        assert.equal(state.stage(1, TSS.COLOROP), TOP.ADD);
        // DirectX 8's D3DTS_WORLD is DirectX 7's world transform
        assert.equal(state.transform(1)[15], 15);
        assert.deepEqual(result.renderStates[0], [RS.LIGHTING, 0]);
    });

    test('primitive ops become index lists, inline vertices come along', () => {
        const commands = new Commands()
            .op(OP.TRIANGLESTRIP, 2)
            .u16(4)
            .op(OP.INDEXEDTRIANGLELIST2, 1)
            .u16(10)
            .u16(0)
            .u16(2)
            .u16(1)
            .op(OP.TRIANGLEFAN_IMM, 1)
            .u32(0);
        while (commands.bytes.length % 4) commands.u8(0);
        for (let i = 0; i < 3 * 16; i++) commands.u8(i);
        const { calls } = run(commands);
        assert.deepEqual(calls, [
            ['primitives', 'triangle', [4, 5, 6, 5, 7, 6], null],
            ['primitives', 'triangle', [10, 12, 11], null],
            ['primitives', 'triangle', [1, 2, 0], 48],
        ]);
    });

    test('DirectX 8 ops reach the sink', () => {
        const commands = new Commands()
            .op(OP.SETVERTEXSHADER, 1)
            .u32(0x142)
            .op(OP.SETSTREAMSOURCE, 1)
            .u32(0)
            .u32(7)
            .u32(24)
            .op(OP.SETINDICES, 1)
            .u32(8)
            .u32(4)
            .op(OP.DRAWINDEXEDPRIMITIVE, 1)
            .u32(PT.TRIANGLELIST)
            .u32(100)
            .u32(0)
            .u32(4)
            .u32(6)
            .u32(2);
        const { calls } = run(commands);
        assert.deepEqual(calls, [
            ['setVertexShader', 0x142],
            ['setStreamSource', 0, 7, 24],
            ['setIndices', 8, 4],
            ['drawIndexed', PT.TRIANGLELIST, 100, 6, 2, false],
        ]);
    });

    test('state blocks record instead of applying, and capture the current values', () => {
        const blocks: StateBlocks = new Map();
        const state = new State();
        const stateset = (operation: number, handle: number) =>
            new Commands().op(OP.STATESET, 1).u32(operation).u32(handle).u32(0);
        const lighting = (value: number) => new Commands().op(OP.RENDERSTATE, 1).u32(RS.LIGHTING).u32(value);
        const recording = { handle: null };
        const go = (commands: Commands) => decodeDp2(commands.data, 1, 0, state, blocks, recorder().sink, recording);
        go(stateset(0, 5));
        go(lighting(0));
        go(stateset(1, 5));
        assert.equal(state.rs[RS.LIGHTING], 1, 'recorded, not applied');
        go(stateset(3, 5));
        assert.equal(state.rs[RS.LIGHTING], 0, 'applied by EXECUTE');
        go(lighting(1));
        go(stateset(4, 5));
        go(lighting(0));
        go(stateset(3, 5));
        assert.equal(state.rs[RS.LIGHTING], 1, 'CAPTURE took the value of then');
    });

    test('created state blocks hold the current values of their kind of state', () => {
        const blocks: StateBlocks = new Map();
        const state = new State();
        const recording = { handle: null };
        const go = (commands: Commands) => decodeDp2(commands.data, 1, 0, state, blocks, recorder().sink, recording);
        const create = (handle: number, type: number) => new Commands().op(OP.STATESET, 1).u32(5).u32(handle).u32(type);
        const states = (lighting: number, zfunc: number) =>
            new Commands().op(OP.RENDERSTATE, 2).u32(RS.LIGHTING).u32(lighting).u32(RS.ZFUNC).u32(zfunc);
        go(states(0, 2));
        go(create(1, 1)); // D3DSBT_ALL
        go(create(2, 2)); // D3DSBT_PIXELSTATE
        go(states(1, 4));
        go(new Commands().op(OP.STATESET, 1).u32(3).u32(2).u32(0));
        assert.deepEqual([state.rs[RS.LIGHTING], state.rs[RS.ZFUNC]], [1, 2], 'pixel state only');
        go(new Commands().op(OP.STATESET, 1).u32(3).u32(1).u32(0));
        assert.equal(state.rs[RS.LIGHTING], 0, 'and everything');
    });

    test('MULTIPLYTRANSFORM multiplies before the current matrix, also into state blocks', () => {
        const state = new State();
        const blocks: StateBlocks = new Map();
        const recording = { handle: null };
        const go = (commands: Commands) => decodeDp2(commands.data, 1, 0, state, blocks, recorder().sink, recording);
        const stateset = (operation: number) => new Commands().op(OP.STATESET, 1).u32(operation).u32(1).u32(0);
        state.setTransform(1, new Float32Array([2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]));
        const multiply = new Commands().op(OP.MULTIPLYTRANSFORM, 1).u32(256);
        for (const value of [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 0, 0, 1]) multiply.f32(value);
        go(stateset(0));
        go(multiply);
        go(stateset(1));
        assert.equal(state.transform(1)[12], 0, 'recorded, not applied');
        go(stateset(3));
        // translate * scale: the translation is scaled too
        assert.equal(state.transform(1)[12], 10);
    });

    test('malformed buffers fail at the offset of their command', () => {
        assert.throws(
            () => run(new Commands().op(OP.RENDERSTATE, 1).u32(1).u32(2).op(200, 0)),
            // The render states before it are still written back
            (error: Dp2Error) => error.offset === 12 && error.renderStates.length === 1,
        );
        assert.throws(
            () => run(new Commands().op(OP.RENDERSTATE, 2).u32(1)),
            (error: Dp2Error) => error.offset === 0,
        );
    });
});

describe('Direct3D state', () => {
    test('DirectX 5 texture blending sets stage 0', () => {
        const state = new State();
        state.setRenderState(RS.TEXTUREMAPBLEND, 3); // DECALALPHA
        assert.equal(state.stage(0, TSS.COLOROP), TOP.BLENDTEXTUREALPHA);
        assert.equal(state.stage(0, TSS.ALPHAOP), TOP.SELECTARG2);
        state.setRenderState(RS.TEXTUREMIN, 6); // LINEARMIPLINEAR
        assert.deepEqual([state.stage(0, TSS.MINFILTER), state.stage(0, TSS.MIPFILTER)], [2, 3]);
    });
});

describe('heap rectangles', () => {
    const area = (address: number, rowBytes: number, rows: number) => ({ address, rowBytes, rows, pitch: 4096 });

    test('neighbors in the same rows do not overlap', () => {
        assert.equal(overlaps(area(0, 256, 64), area(256, 256, 64)), false);
        assert.equal(overlaps(area(0, 256, 64), area(255, 256, 64)), true);
        assert.equal(overlaps(area(0, 256, 64), area(64 * 4096, 256, 8)), false);
        assert.equal(overlaps(area(0, 256, 64), area(63 * 4096 + 100, 16, 1)), true);
        // Linear buffers cover whole rows of the heap
        assert.equal(overlaps(area(0, 256, 64), { address: 1000, rowBytes: 4096, rows: 1, pitch: 4096 }), true);
    });
});

describe('saved sessions', () => {
    test('the state and the surfaces survive a structured clone', async () => {
        const { D3dHost } = await import('../src/gpu/d3d/host.ts');
        const protocol = await import('../src/gpu/protocol.ts');
        const cpu = {
            mem8: new Uint8Array(4096),
            cr: new Int32Array(8),
            devices: { vga: { svga_memory: new Uint8Array(4096) } },
            svga_mark_dirty() {},
        };
        const host = new D3dHost(cpu);
        const surface = [
            protocol.GPU_OP_D3D_SURFACE,
            1,
            2,
            3,
            protocol.GPU_D3D_TEXTURE,
            protocol.GPU_FORMAT_RGB565,
            2,
            2,
            0,
            64,
            4,
            0,
            0,
        ];
        assert.equal(
            host.execute(new Uint32Array(surface), () => true),
            protocol.V86_GPU_DONE,
        );
        const restored = new D3dHost(cpu);
        restored.restore(structuredClone(host.snapshot()));
        assert.equal(restored.surfaces.find(1, 2)?.surface.format, protocol.GPU_FORMAT_RGB565);

        const state = new State();
        state.setRenderState(RS.LIGHTING, 0);
        state.setLight(3, true, null);
        const copy = State.from(structuredClone(state.snapshot()));
        assert.equal(copy.rs[RS.LIGHTING], 0);
        assert.equal(copy.activeLights().length, 1);
        assert.equal(copy.rsFloat[RS.FOGEND], 1);
    });
});
