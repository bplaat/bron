/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The DrawPrimitives2 decoder: primitives, state changes, DirectX 8 ops, state blocks and malformed buffers

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import {
    decode,
    Dp2Error,
    Indices,
    OP,
    primitives,
    PT,
    type Kind,
    type Rect,
    type Sink,
    type StateBlocks,
} from '../../../src/gpu/d3d/dp2.ts';
import { RS, State, TOP, TSS } from '../../../src/gpu/d3d/state.ts';
import { Commands } from './helpers.ts';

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
    const result = decode(commands.data, 1 << 16, stride, state, blocks, sink, { handle: null });
    return { calls, state, result };
}

// Decodes buffers one after the other into the same state and state blocks, like the calls of a program
function session(state = new State()) {
    const blocks: StateBlocks = new Map();
    const recording = { handle: null };
    return (commands: Commands) => decode(commands.data, 1, 0, state, blocks, recorder().sink, recording);
}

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
        const state = new State();
        const go = session(state);
        const stateset = (operation: number, handle: number) =>
            new Commands().op(OP.STATESET, 1).u32(operation).u32(handle).u32(0);
        const lighting = (value: number) => new Commands().op(OP.RENDERSTATE, 1).u32(RS.LIGHTING).u32(value);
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
        const state = new State();
        const go = session(state);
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
        const go = session(state);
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
