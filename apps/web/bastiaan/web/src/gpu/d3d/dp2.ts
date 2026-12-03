/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The DrawPrimitives2 command stream of d3dhal.h: D3DHAL_DP2COMMAND headers (op, reserved, count) each followed by
// their structures. State changes go to the context's state, or into the state block being recorded; primitives
// become index lists into the vertex buffer, or into vertices inline in the stream for the _IMM ops.

import { FILL, LIGHT_WORDS, MATERIAL_WORDS, type Recorded, RS, State } from './state.ts';

export const OP = {
    POINTS: 1,
    INDEXEDLINELIST: 2,
    INDEXEDTRIANGLELIST: 3,
    RENDERSTATE: 8,
    LINELIST: 15,
    LINESTRIP: 16,
    INDEXEDLINESTRIP: 17,
    TRIANGLELIST: 18,
    TRIANGLESTRIP: 19,
    INDEXEDTRIANGLESTRIP: 20,
    TRIANGLEFAN: 21,
    INDEXEDTRIANGLEFAN: 22,
    TRIANGLEFAN_IMM: 23,
    LINELIST_IMM: 24,
    TEXTURESTAGESTATE: 25,
    INDEXEDTRIANGLELIST2: 26,
    INDEXEDLINELIST2: 27,
    VIEWPORTINFO: 28,
    WINFO: 29,
    SETPALETTE: 30,
    UPDATEPALETTE: 31,
    ZRANGE: 32,
    SETMATERIAL: 33,
    SETLIGHT: 34,
    CREATELIGHT: 35,
    SETTRANSFORM: 36,
    TEXBLT: 38,
    STATESET: 39,
    SETPRIORITY: 40,
    SETRENDERTARGET: 41,
    CLEAR: 42,
    SETTEXLOD: 43,
    SETCLIPPLANE: 44,
    // DirectX 8
    CREATEVERTEXSHADER: 45,
    DELETEVERTEXSHADER: 46,
    SETVERTEXSHADER: 47,
    SETVERTEXSHADERCONST: 48,
    SETSTREAMSOURCE: 49,
    SETSTREAMSOURCEUM: 50,
    SETINDICES: 51,
    DRAWPRIMITIVE: 52,
    DRAWINDEXEDPRIMITIVE: 53,
    CREATEPIXELSHADER: 54,
    DELETEPIXELSHADER: 55,
    SETPIXELSHADER: 56,
    SETPIXELSHADERCONST: 57,
    CLIPPEDTRIANGLEFAN: 58,
    DRAWPRIMITIVE2: 59,
    DRAWINDEXEDPRIMITIVE2: 60,
    VOLUMEBLT: 63,
    BUFFERBLT: 64,
    MULTIPLYTRANSFORM: 65,
    ADDDIRTYRECT: 66,
    ADDDIRTYBOX: 67,
} as const;

const STATESET = { BEGIN: 0, END: 1, DELETE: 2, EXECUTE: 3, CAPTURE: 4, CREATE: 5 };
const SETLIGHT = { ENABLE: 0, DISABLE: 1, DATA: 2 };

export type Kind = 'point' | 'line' | 'triangle';

export interface Rect {
    left: number;
    top: number;
    right: number;
    bottom: number;
}

// What the decoder hands on, besides state changes
export interface Sink {
    // Indices into the vertex buffer, or into `immediate` vertices when given
    primitives(kind: Kind, indices: Uint32Array, immediate: Uint8Array | null): void;
    clear(flags: number, color: number, depth: number, stencil: number, rects: Rect[]): void;
    setRenderTarget(target: number, zbuffer: number): void;
    texBlt(dst: number, src: number, x: number, y: number, rect: Rect, flags: number): void;
    setPalette(palette: number, flags: number, surface: number): void;
    updatePalette(palette: number, start: number, entries: Uint8Array): void;
    // DirectX 8: vertex shaders are an FVF or a declaration without function for the fixed function pipeline
    createVertexShader(handle: number, declaration: Uint32Array, codeSize: number): void;
    deleteVertexShader(handle: number): void;
    setVertexShader(handle: number): void;
    // A stream from a vertex buffer, or from the call's user memory vertices when the handle is null
    setStreamSource(stream: number, handle: number | null, stride: number): void;
    setIndices(handle: number, stride: number): void;
    // D3DPRIMITIVETYPE with a first vertex (or byte offset) and a primitive count
    draw(type: number, start: number, count: number, bytes: boolean, edges?: number): void;
    drawIndexed(type: number, base: number, start: number, count: number, bytes: boolean): void;
    bufferBlt(dst: number, src: number, offset: number, srcOffset: number, size: number): void;
    dirty(surface: number): void;
}

// D3DPRIMITIVETYPE
export const PT = { POINTLIST: 1, LINELIST: 2, LINESTRIP: 3, TRIANGLELIST: 4, TRIANGLESTRIP: 5, TRIANGLEFAN: 6 };

// A clipped fan has flags for the outside edges, starting at its center vertex.
export function fanEdges(count: number, flags: number, first: number, out: Indices) {
    if (count === 0) return;
    const last = count + 1;
    for (let edge = 0; edge <= last && edge < 32; edge++) {
        if (flags & (1 << edge)) out.push(first + edge, edge === last ? first : first + edge + 1);
    }
}

// The primitives of a D3DPRIMITIVETYPE as lists of points, lines or triangles over the vertices `v(0)` on
export function primitives(type: number, count: number, v: (i: number) => number, out: Indices): Kind | null {
    switch (type) {
        case PT.POINTLIST:
            for (let i = 0; i < count; i++) out.push(v(i));
            return 'point';
        case PT.LINELIST:
            for (let i = 0; i < count * 2; i++) out.push(v(i));
            return 'line';
        case PT.LINESTRIP:
            for (let i = 0; i < count; i++) out.push(v(i), v(i + 1));
            return 'line';
        case PT.TRIANGLELIST:
            for (let i = 0; i < count * 3; i++) out.push(v(i));
            return 'triangle';
        case PT.TRIANGLESTRIP:
            // Strips keep the winding of their first triangle, and their first vertex for flat shading
            for (let i = 0; i < count; i++) {
                if (i & 1) out.push(v(i), v(i + 2), v(i + 1));
                else out.push(v(i), v(i + 1), v(i + 2));
            }
            return 'triangle';
        case PT.TRIANGLEFAN:
            // Fans turn around their first vertex, flat shading takes the second
            for (let i = 0; i < count; i++) out.push(v(i + 1), v(i + 2), v(0));
            return 'triangle';
        default:
            return null;
    }
}

export class Dp2Error extends Error {
    offset: number;
    // The render states the commands before it set
    renderStates: [number, number][] = [];

    constructor(offset: number, message: string) {
        super(message);
        this.offset = offset;
    }
}

// Indices of one primitive op, reused between ops
export class Indices {
    data = new Uint32Array(4096);
    length = 0;

    reset() {
        this.length = 0;
    }

    push(a: number, b?: number, c?: number) {
        if (this.length + 3 > this.data.length) {
            const grown = new Uint32Array(this.data.length * 2);
            grown.set(this.data);
            this.data = grown;
        }
        this.data[this.length++] = a;
        if (b !== undefined) this.data[this.length++] = b;
        if (c !== undefined) this.data[this.length++] = c;
    }

    view() {
        return this.data.subarray(0, this.length);
    }
}

// The state blocks of a context, by handle
export type StateBlocks = Map<number, Recorded[]>;

export interface Dp2Result {
    // Render states to write back into the runtime's array: state, value
    renderStates: [number, number][];
}

// The commands at guest address `base`, the _IMM ops align their vertices to its dwords
export function decode(
    commands: Uint8Array,
    vertexLimit: number,
    stride: number,
    state: State,
    blocks: StateBlocks,
    sink: Sink,
    recording: { handle: number | null },
    base = 0,
): Dp2Result {
    const view = new DataView(commands.buffer, commands.byteOffset, commands.byteLength);
    const indices = new Indices();
    const renderStates: [number, number][] = [];
    let at = 0;
    // An error at the current command, with the render states the commands before it set
    const fail = (message: string) => Object.assign(new Dp2Error(at, message), { renderStates });
    const need = (offset: number, bytes: number) => {
        if (offset + bytes > commands.length) throw fail('command past the end of the buffer');
    };
    const u16 = (offset: number) => view.getUint16(offset, true);
    const u32 = (offset: number) => view.getUint32(offset, true);
    const f32 = (offset: number) => view.getFloat32(offset, true);
    const floats = (offset: number, count: number) => {
        const out = new Float32Array(count);
        for (let i = 0; i < count; i++) out[i] = f32(offset + i * 4);
        return out;
    };
    const vertex = (index: number) => {
        if (index >= vertexLimit) throw fail(`vertex ${index} past the limit`);
        return index;
    };
    // A state change: recorded into the state block between BEGIN and END, else applied
    const change = (recorded: Recorded) => {
        if (recording.handle !== null) blocks.get(recording.handle)?.push(recorded);
        else state.apply(recorded);
    };
    const emit = (kind: Kind, immediate: Uint8Array | null = null) => {
        if (indices.length) sink.primitives(kind, indices.view(), immediate);
        indices.reset();
    };

    while (at < commands.length) {
        need(at, 4);
        const op = commands[at];
        const count = u16(at + 2);
        let p = at + 4;
        switch (op) {
            case OP.POINTS:
                need(p, count * 4);
                for (let i = 0; i < count; i++, p += 4) {
                    const [n, start] = [u16(p), u16(p + 2)];
                    for (let v = 0; v < n; v++) indices.push(vertex(start + v));
                }
                emit('point');
                break;
            case OP.LINELIST: {
                need(p, 2);
                const start = u16(p);
                p += 2;
                for (let i = 0; i < count * 2; i++) indices.push(vertex(start + i));
                emit('line');
                break;
            }
            case OP.INDEXEDLINELIST:
                need(p, count * 4);
                for (let i = 0; i < count; i++, p += 4) indices.push(vertex(u16(p)), vertex(u16(p + 2)));
                emit('line');
                break;
            case OP.LINESTRIP: {
                need(p, 2);
                const start = u16(p);
                p += 2;
                for (let i = 0; i < count; i++) indices.push(vertex(start + i), vertex(start + i + 1));
                emit('line');
                break;
            }
            case OP.INDEXEDLINESTRIP: {
                need(p, 2 + (count + 1) * 2);
                const start = u16(p);
                p += 2;
                for (let i = 0; i < count; i++)
                    indices.push(vertex(start + u16(p + i * 2)), vertex(start + u16(p + i * 2 + 2)));
                p += (count + 1) * 2;
                emit('line');
                break;
            }
            case OP.INDEXEDLINELIST2: {
                need(p, 2 + count * 4);
                const start = u16(p);
                p += 2;
                for (let i = 0; i < count * 2; i++) indices.push(vertex(start + u16(p + i * 2)));
                p += count * 4;
                emit('line');
                break;
            }
            case OP.TRIANGLELIST: {
                need(p, 2);
                const start = u16(p);
                p += 2;
                for (let i = 0; i < count * 3; i++) indices.push(vertex(start + i));
                emit('triangle');
                break;
            }
            case OP.INDEXEDTRIANGLELIST: {
                need(p, count * 8);
                const wireframe = state.rs[RS.FILLMODE] === FILL.WIREFRAME;
                for (let i = 0; i < count; i++, p += 8) {
                    const [a, b, c] = [vertex(u16(p)), vertex(u16(p + 2)), vertex(u16(p + 4))];
                    if (wireframe) {
                        const edges = u16(p + 6);
                        if (edges & 0x100) indices.push(a, b);
                        if (edges & 0x200) indices.push(b, c);
                        if (edges & 0x400) indices.push(c, a);
                    } else indices.push(a, b, c);
                }
                emit(wireframe ? 'line' : 'triangle');
                break;
            }
            case OP.INDEXEDTRIANGLELIST2: {
                need(p, 2 + count * 6);
                const start = u16(p);
                p += 2;
                for (let i = 0; i < count * 3; i++) indices.push(vertex(start + u16(p + i * 2)));
                p += count * 6;
                emit('triangle');
                break;
            }
            case OP.TRIANGLESTRIP:
            case OP.INDEXEDTRIANGLESTRIP:
            case OP.TRIANGLEFAN:
            case OP.INDEXEDTRIANGLEFAN: {
                const indexed = op === OP.INDEXEDTRIANGLESTRIP || op === OP.INDEXEDTRIANGLEFAN;
                need(p, 2 + (indexed ? (count + 2) * 2 : 0));
                const start = u16(p);
                p += 2;
                const v = (i: number) => vertex(indexed ? start + u16(p + i * 2) : start + i);
                const fan = op === OP.TRIANGLEFAN || op === OP.INDEXEDTRIANGLEFAN;
                primitives(fan ? PT.TRIANGLEFAN : PT.TRIANGLESTRIP, count, v, indices);
                if (indexed) p += (count + 2) * 2;
                emit('triangle');
                break;
            }
            case OP.TRIANGLEFAN_IMM:
            case OP.LINELIST_IMM: {
                const fan = op === OP.TRIANGLEFAN_IMM;
                const wireframe = fan && state.rs[RS.FILLMODE] === FILL.WIREFRAME;
                let edges = 0;
                if (fan) {
                    need(p, 4);
                    edges = u32(p);
                    p += 4;
                }
                p += (4 - ((base + p) & 3)) & 3;
                const vertices = fan ? count + 2 : count * 2;
                need(p, vertices * stride);
                const immediate = commands.slice(p, p + vertices * stride);
                if (wireframe) fanEdges(count, edges, 0, indices);
                else if (fan) primitives(PT.TRIANGLEFAN, count, (i) => i, indices);
                else for (let i = 0; i < vertices; i++) indices.push(i);
                p += vertices * stride;
                emit(fan && !wireframe ? 'triangle' : 'line', immediate);
                break;
            }
            case OP.RENDERSTATE:
                need(p, count * 8);
                for (let i = 0; i < count; i++, p += 8) {
                    const [rs, value] = [u32(p), u32(p + 4)];
                    change({ kind: 'rs', state: rs, value });
                    if (recording.handle === null) renderStates.push([rs, value]);
                }
                break;
            case OP.TEXTURESTAGESTATE:
                need(p, count * 8);
                for (let i = 0; i < count; i++, p += 8)
                    change({ kind: 'tss', stage: u16(p), state: u16(p + 2), value: u32(p + 4) });
                break;
            case OP.VIEWPORTINFO:
                need(p, count * 16);
                for (let i = 0; i < count; i++, p += 16)
                    change({ kind: 'viewport', viewport: [u32(p), u32(p + 4), u32(p + 8), u32(p + 12)] });
                break;
            case OP.WINFO:
                need(p, count * 8);
                for (let i = 0; i < count; i++, p += 8) change({ kind: 'wrange', wrange: [f32(p), f32(p + 4)] });
                break;
            case OP.ZRANGE:
                need(p, count * 8);
                for (let i = 0; i < count; i++, p += 8) change({ kind: 'zrange', zrange: [f32(p), f32(p + 4)] });
                break;
            case OP.SETMATERIAL:
                need(p, count * MATERIAL_WORDS * 4);
                for (let i = 0; i < count; i++, p += MATERIAL_WORDS * 4)
                    change({ kind: 'material', data: floats(p, MATERIAL_WORDS) });
                break;
            case OP.SETLIGHT:
                for (let i = 0; i < count; i++) {
                    need(p, 8);
                    const [index, type] = [u32(p), u32(p + 4)];
                    p += 8;
                    if (type === SETLIGHT.DATA) {
                        need(p, LIGHT_WORDS * 4);
                        const data = floats(p, LIGHT_WORDS);
                        data[0] = u32(p);
                        change({ kind: 'light', index, enabled: null, data });
                        p += LIGHT_WORDS * 4;
                    } else {
                        change({ kind: 'light', index, enabled: type === SETLIGHT.ENABLE, data: null });
                    }
                }
                break;
            case OP.CREATELIGHT:
                need(p, count * 4);
                p += count * 4;
                break;
            case OP.SETTRANSFORM:
                need(p, count * 68);
                for (let i = 0; i < count; i++, p += 68)
                    change({ kind: 'transform', type: u32(p), matrix: floats(p + 4, 16) });
                break;
            case OP.MULTIPLYTRANSFORM:
                need(p, count * 68);
                for (let i = 0; i < count; i++, p += 68) {
                    const type = u32(p);
                    change({ kind: 'transform', type, matrix: state.multiplied(type, floats(p + 4, 16)) });
                }
                break;
            case OP.CREATEVERTEXSHADER:
                for (let i = 0; i < count; i++) {
                    need(p, 12);
                    const [handle, declSize, codeSize] = [u32(p), u32(p + 4), u32(p + 8)];
                    need(p + 12, declSize + codeSize);
                    const declaration = new Uint32Array(commands.slice(p + 12, p + 12 + (declSize & ~3)).buffer);
                    sink.createVertexShader(handle, declaration, codeSize);
                    p += 12 + declSize + codeSize;
                }
                break;
            case OP.DELETEVERTEXSHADER:
            case OP.SETVERTEXSHADER:
                need(p, count * 4);
                for (let i = 0; i < count; i++, p += 4) {
                    if (op === OP.SETVERTEXSHADER) sink.setVertexShader(u32(p));
                    else sink.deleteVertexShader(u32(p));
                }
                break;
            case OP.SETVERTEXSHADERCONST:
            case OP.SETPIXELSHADERCONST:
                // Shader constants, without shaders in the caps nothing reads them
                for (let i = 0; i < count; i++) {
                    need(p, 8);
                    const size = 8 + u32(p + 4) * 16;
                    need(p, size);
                    p += size;
                }
                break;
            case OP.CREATEPIXELSHADER:
                for (let i = 0; i < count; i++) {
                    need(p, 8);
                    const size = 8 + u32(p + 4);
                    need(p, size);
                    p += size;
                }
                break;
            case OP.DELETEPIXELSHADER:
            case OP.SETPIXELSHADER:
                need(p, count * 4);
                p += count * 4;
                break;
            case OP.SETSTREAMSOURCE:
                need(p, count * 12);
                for (let i = 0; i < count; i++, p += 12) sink.setStreamSource(u32(p), u32(p + 4), u32(p + 8));
                break;
            case OP.SETSTREAMSOURCEUM:
                need(p, count * 8);
                for (let i = 0; i < count; i++, p += 8) sink.setStreamSource(u32(p), null, u32(p + 4));
                break;
            case OP.SETINDICES:
                need(p, count * 8);
                for (let i = 0; i < count; i++, p += 8) sink.setIndices(u32(p), u32(p + 4));
                break;
            case OP.DRAWPRIMITIVE:
            case OP.DRAWPRIMITIVE2:
                need(p, count * 12);
                for (let i = 0; i < count; i++, p += 12)
                    sink.draw(u32(p), u32(p + 4), u32(p + 8), op === OP.DRAWPRIMITIVE2);
                break;
            case OP.CLIPPEDTRIANGLEFAN:
                // D3DHAL_CLIPPEDTRIANGLEFAN: first vertex offset in bytes, edge flags, primitive count
                need(p, count * 12);
                for (let i = 0; i < count; i++, p += 12)
                    sink.draw(PT.TRIANGLEFAN, u32(p), u32(p + 8), true, u32(p + 4));
                break;
            case OP.DRAWINDEXEDPRIMITIVE:
            case OP.DRAWINDEXEDPRIMITIVE2:
                // Type, base vertex (index or byte offset), minimum index, vertex count, start (index or byte offset)
                // and primitive count; the vertex range is the runtime's hint, the indices tell
                need(p, count * 24);
                for (let i = 0; i < count; i++, p += 24)
                    sink.drawIndexed(
                        u32(p),
                        view.getInt32(p + 4, true),
                        u32(p + 16),
                        u32(p + 20),
                        op === OP.DRAWINDEXEDPRIMITIVE2,
                    );
                break;
            case OP.VOLUMEBLT:
                // Volume textures aren't in the caps
                need(p, count * 48);
                p += count * 48;
                break;
            case OP.BUFFERBLT:
                need(p, count * 24);
                for (let i = 0; i < count; i++, p += 24)
                    sink.bufferBlt(u32(p), u32(p + 4), u32(p + 8), u32(p + 12), u32(p + 16));
                break;
            case OP.ADDDIRTYRECT:
            case OP.ADDDIRTYBOX: {
                const size = op === OP.ADDDIRTYRECT ? 20 : 28;
                need(p, count * size);
                for (let i = 0; i < count; i++, p += size) sink.dirty(u32(p));
                break;
            }
            case OP.SETCLIPPLANE:
                need(p, count * 20);
                for (let i = 0; i < count; i++, p += 20)
                    change({ kind: 'clipplane', index: u32(p), plane: floats(p + 4, 4) });
                break;
            case OP.TEXBLT:
                need(p, count * 36);
                for (let i = 0; i < count; i++, p += 36)
                    sink.texBlt(
                        u32(p),
                        u32(p + 4),
                        view.getInt32(p + 8, true),
                        view.getInt32(p + 12, true),
                        rect(view, p + 16),
                        u32(p + 32),
                    );
                break;
            case OP.STATESET:
                need(p, count * 12);
                for (let i = 0; i < count; i++, p += 12) {
                    const [operation, handle] = [u32(p), u32(p + 4)];
                    if (operation === STATESET.BEGIN) {
                        blocks.set(handle, []);
                        recording.handle = handle;
                    } else if (operation === STATESET.END) {
                        recording.handle = null;
                    } else if (operation === STATESET.DELETE) {
                        blocks.delete(handle);
                    } else if (operation === STATESET.EXECUTE) {
                        for (const recorded of blocks.get(handle) ?? []) {
                            state.apply(recorded);
                            if (recorded.kind === 'rs') renderStates.push([recorded.state, recorded.value]);
                        }
                    } else if (operation === STATESET.CREATE) {
                        blocks.set(handle, state.createBlock(u32(p + 8)));
                    } else if (operation === STATESET.CAPTURE) {
                        const block = blocks.get(handle);
                        if (block)
                            blocks.set(
                                handle,
                                block.map((recorded) => state.capture(recorded)),
                            );
                    }
                }
                break;
            case OP.SETPRIORITY:
            case OP.SETTEXLOD:
                need(p, count * 8);
                p += count * 8;
                break;
            case OP.SETRENDERTARGET:
                need(p, count * 8);
                for (let i = 0; i < count; i++, p += 8) sink.setRenderTarget(u32(p), u32(p + 4));
                break;
            case OP.CLEAR: {
                need(p, 16 + count * 16);
                const rects = Array.from({ length: count }, (_, i) => rect(view, p + 16 + i * 16));
                sink.clear(u32(p), u32(p + 4), f32(p + 8), u32(p + 12), rects);
                p += 16 + count * 16;
                break;
            }
            case OP.SETPALETTE:
                need(p, count * 12);
                for (let i = 0; i < count; i++, p += 12) sink.setPalette(u32(p), u32(p + 4), u32(p + 8));
                break;
            case OP.UPDATEPALETTE:
                for (let i = 0; i < count; i++) {
                    need(p, 8);
                    const [palette, start, entries] = [u32(p), u16(p + 4), u16(p + 6)];
                    need(p + 8, entries * 4);
                    sink.updatePalette(palette, start, commands.slice(p + 8, p + 8 + entries * 4));
                    p += 8 + entries * 4;
                }
                break;
            default:
                throw fail(`unknown operation ${op}`);
        }
        at = p;
    }
    return { renderStates };
}

function rect(view: DataView, at: number): Rect {
    return {
        left: view.getInt32(at, true),
        top: view.getInt32(at + 4, true),
        right: view.getInt32(at + 8, true),
        bottom: view.getInt32(at + 12, true),
    };
}
