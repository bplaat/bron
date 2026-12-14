/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// A Direct3D context with a backend that keeps the batches it would render: clears clipped to the viewport, their
// color, depth and stencil, and the blending, culling and depth state of draws as DirectX 6 programs set them

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import type { Backend, Batch, Clear, Draw } from '../../../src/gpu/d3d/backends/backend.ts';
import { Context, RUNTIME_DX7, RUNTIME_DX8 } from '../../../src/gpu/d3d/context.ts';
import { OP } from '../../../src/gpu/d3d/dp2.ts';
import { decode } from '../../../src/gpu/d3d/formats.ts';
import { CULL, RS, TA, TOP, TSS } from '../../../src/gpu/d3d/state.ts';
import { Surfaces } from '../../../src/gpu/d3d/surfaces.ts';
import {
    GPU_D3D_COLOR_KEY,
    GPU_D3D_RENDER_TARGET,
    GPU_D3D_TEXTURE,
    GPU_D3D_Z_BUFFER,
    GPU_FORMAT_ARGB1555,
    GPU_FORMAT_ARGB8888,
    GPU_FORMAT_P8,
    GPU_FORMAT_RGB565,
    GPU_FORMAT_Z16,
    GPU_FORMAT_Z24S8,
} from '../../../src/gpu/protocol.ts';
import { BLEND, CMPFUNC, Commands, d3dCpu, FVF, surfaceCommand, TBLEND } from './helpers.ts';

const D3DCLEAR = { TARGET: 1, ZBUFFER: 2, STENCIL: 4 };
// Surfaces of 64x64 pixels, their handles are their addresses plus one
const TARGET = 0x00000;
const ZBUFFER = 0x10000;
const TEXTURE = 0x20000;
const handle = (address: number) => address + 1;
// The word of a draw's uniforms where the stage words start
const STAGES = 780;

function setup({ target = GPU_FORMAT_RGB565, zbuffer = GPU_FORMAT_Z16 as number | null, runtime = RUNTIME_DX7 } = {}) {
    const surfaces = new Surfaces(d3dCpu(1 << 20));
    const register = (flags: number, format: number, address: number, bytes = 2) =>
        assert.ok(
            surfaces.register(surfaceCommand(flags, format, { address, pitch: 64 * bytes, width: 64, height: 64 })),
        );
    register(GPU_D3D_RENDER_TARGET, target, TARGET, target === GPU_FORMAT_ARGB8888 ? 4 : 2);
    if (zbuffer !== null) register(GPU_D3D_Z_BUFFER, zbuffer, ZBUFFER, zbuffer === GPU_FORMAT_Z24S8 ? 4 : 2);
    const batches: Batch[] = [];
    const backend = {
        name: 'test',
        compressed: false,
        draws: 0,
        render(batch: Batch) {
            batches.push({ ...batch, uniforms: batch.uniforms.slice() });
        },
    } as unknown as Backend;
    const context = new Context(1, 1, 0, runtime, backend, surfaces);
    context.target = handle(TARGET);
    context.zbuffer = zbuffer === null ? 0 : handle(ZBUFFER);
    const items = () => batches.flatMap((batch) => batch.passes.flatMap((pass) => pass.items));
    return { surfaces, backend, context, batches, items };
}

// Clears and returns what the backend got
function clear(
    context: Context,
    items: () => (Draw | Clear)[],
    flags: number,
    rects: [number, number, number, number][] = [],
    color = 0,
    depth = 1,
    stencil = 0,
) {
    const list = rects.map(([left, top, right, bottom]) => ({ left, top, right, bottom }));
    context.clear(flags, color, depth, stencil, list);
    context.flush();
    return items() as Clear[];
}

// One triangle of three D3DTLVERTEX after the render states, what the backend got for it
function draw(context: Context, items: () => (Draw | Clear)[], states: number[] = [], fvf = FVF.TLVERTEX) {
    const commands = new Commands();
    if (states.length) commands.states(...states);
    commands.op(OP.TRIANGLELIST, 1).u16(0);
    const vertices = new Uint8Array(3 * 32);
    context.execute(commands.data, 0, fvf, (offset, length) => vertices.slice(offset, offset + length));
    return items().at(-1) as Draw;
}

describe('Direct3D context', () => {
    test('a clear without rectangles clears the viewport', () => {
        const { context, items } = setup();
        context.state.setViewport([8, 16, 32, 24]);
        const [item] = clear(context, items, D3DCLEAR.TARGET);
        assert.deepEqual(item.rects, [[8, 16, 32, 24]]);
    });

    test('clear rectangles are clipped to the viewport, ones outside it are dropped', () => {
        const { context, items } = setup();
        context.state.setViewport([8, 8, 32, 32]);
        const [item] = clear(context, items, D3DCLEAR.TARGET, [
            [0, 0, 64, 64],
            [10, 12, 20, 30],
            [-5, 30, 12, 100],
            [48, 48, 64, 64],
        ]);
        assert.deepEqual(item.rects, [
            [8, 8, 32, 32],
            [10, 12, 10, 18],
            [8, 30, 4, 10],
        ]);
        const outside = setup();
        assert.deepEqual(clear(outside.context, outside.items, D3DCLEAR.TARGET, [[64, 0, 80, 10]]), []);
    });

    test('the viewport is clipped to the render target', () => {
        const { context, items } = setup();
        context.state.setViewport([32, 32, 640, 480]);
        assert.deepEqual(clear(context, items, D3DCLEAR.TARGET)[0].rects, [[32, 32, 32, 32]]);
    });

    test("a render target without alpha is cleared opaque, one with alpha to the color's alpha", () => {
        const opaque = setup();
        const [item] = clear(opaque.context, opaque.items, D3DCLEAR.TARGET, [], 0x40ff8000);
        assert.deepEqual(item.color, [1, 128 / 255, 0, 1]);
        assert.equal(item.writeMask, 0xf);
        const alpha = setup({ target: GPU_FORMAT_ARGB8888 });
        assert.deepEqual(clear(alpha.context, alpha.items, D3DCLEAR.TARGET, [], 0x40ff8000)[0].color, [
            1,
            128 / 255,
            0,
            64 / 255,
        ]);
    });

    test('clearing only the Z buffer keeps the colors and writes the depth', () => {
        const { context, items } = setup();
        const [item] = clear(context, items, D3DCLEAR.ZBUFFER, [], 0xffffffff, 0.25);
        assert.equal(item.writeMask, 0);
        assert.equal(item.depth, 0.25);
        assert.equal(item.depthStencil?.depthWriteEnabled, true);
        assert.equal(item.depthStencil?.depthCompare, 'always');
        assert.equal(item.depthStencil?.stencilWriteMask, 0);
    });

    test('clearing only the target keeps the depth', () => {
        const { context, items } = setup();
        const [item] = clear(context, items, D3DCLEAR.TARGET);
        assert.equal(item.depthStencil?.depthWriteEnabled, false);
    });

    test('the stencil is cleared only in a Z buffer with stencil bits, to its low byte', () => {
        const without = setup();
        const z16 = clear(without.context, without.items, D3DCLEAR.STENCIL, [], 0, 1, 0x1ab);
        assert.deepEqual(z16, [], 'nothing to clear');
        const { context, items } = setup({ zbuffer: GPU_FORMAT_Z24S8 });
        const [item] = clear(context, items, D3DCLEAR.STENCIL, [], 0, 1, 0x1ab);
        assert.equal(item.stencil, 0xab);
        assert.equal(item.writeMask, 0);
        assert.equal(item.depthStencil?.depthWriteEnabled, false);
        assert.equal(item.depthStencil?.stencilWriteMask, 0xff);
        assert.equal(item.depthStencil?.stencilFront?.passOp, 'replace');
    });

    test('Z buffer clears without a Z buffer do nothing, target clears have no depth state', () => {
        const { context, items } = setup({ zbuffer: null });
        assert.deepEqual(clear(context, items, D3DCLEAR.ZBUFFER | D3DCLEAR.STENCIL), []);
        const [item] = clear(context, items, D3DCLEAR.TARGET | D3DCLEAR.ZBUFFER);
        assert.equal(item.depthStencil, undefined);
    });

    test('nothing renders without a render target', () => {
        const { context, items, batches } = setup();
        context.target = 0;
        clear(context, items, D3DCLEAR.TARGET);
        draw(context, items);
        assert.equal(batches.length, 0);
    });

    test('blending is off until ALPHABLENDENABLE', () => {
        const { context, items } = setup();
        assert.equal(draw(context, items, [RS.SRCBLEND, BLEND.ONE, RS.DESTBLEND, BLEND.ONE]).pipeline.blend, undefined);
    });

    test('SRCBLEND and DESTBLEND become the blend factors of color and alpha', () => {
        const { context, items } = setup();
        const blend = (src: number, dst: number) =>
            draw(context, items, [RS.ALPHABLENDENABLE, 1, RS.SRCBLEND, src, RS.DESTBLEND, dst]).pipeline.blend;
        const additive = { srcFactor: 'one', dstFactor: 'one', operation: 'add' };
        assert.deepEqual(blend(BLEND.ONE, BLEND.ONE), { color: additive, alpha: additive });
        const alpha = { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha', operation: 'add' };
        assert.deepEqual(blend(BLEND.SRCALPHA, BLEND.INVSRCALPHA), { color: alpha, alpha });
        const modulate = { srcFactor: 'dst', dstFactor: 'zero', operation: 'add' };
        assert.deepEqual(blend(BLEND.DESTCOLOR, BLEND.ZERO), { color: modulate, alpha: modulate });
        assert.deepEqual(blend(BLEND.ZERO, BLEND.SRCCOLOR)?.color, {
            srcFactor: 'zero',
            dstFactor: 'src',
            operation: 'add',
        });
    });

    test('BOTHSRCALPHA and BOTHINVSRCALPHA set both factors, whatever DESTBLEND says', () => {
        const { context, items } = setup();
        const blend = (src: number) =>
            draw(context, items, [RS.ALPHABLENDENABLE, 1, RS.SRCBLEND, src, RS.DESTBLEND, BLEND.ONE]).pipeline.blend
                ?.color;
        assert.deepEqual(blend(BLEND.BOTHSRCALPHA), {
            srcFactor: 'src-alpha',
            dstFactor: 'one-minus-src-alpha',
            operation: 'add',
        });
        assert.deepEqual(blend(BLEND.BOTHINVSRCALPHA), {
            srcFactor: 'one-minus-src-alpha',
            dstFactor: 'src-alpha',
            operation: 'add',
        });
    });

    test('all advertised stencil operations reach the appropriate pipeline fields', () => {
        const { context, items } = setup({ zbuffer: GPU_FORMAT_Z24S8 });
        const modes: GPUStencilOperation[] = [
            'keep',
            'zero',
            'replace',
            'increment-clamp',
            'decrement-clamp',
            'invert',
            'increment-wrap',
            'decrement-wrap',
        ];
        for (const [index, mode] of modes.entries()) {
            const value = index + 1;
            const stencil = draw(context, items, [
                RS.STENCILENABLE,
                1,
                RS.STENCILFAIL,
                value,
                RS.STENCILZFAIL,
                value,
                RS.STENCILPASS,
                value,
            ]).pipeline.depthStencil!.stencilFront!;
            assert.deepEqual([stencil.failOp, stencil.depthFailOp, stencil.passOp], [mode, mode, mode]);
        }
    });

    // Direct3D's screen has y down, so the winding WebGPU sees in its framebuffer coordinates is Direct3D's
    test('CULLMODE culls the triangles of its winding on the screen, CCW by default', () => {
        const { context, items } = setup();
        const cull = (states: number[] = []) => {
            const { cullMode, frontFace } = draw(context, items, states).pipeline;
            return [cullMode, frontFace];
        };
        assert.deepEqual(cull(), ['back', 'cw']);
        assert.deepEqual(cull([RS.CULLMODE, CULL.CW]), ['back', 'ccw']);
        assert.deepEqual(cull([RS.CULLMODE, CULL.CCW]), ['back', 'cw']);
        assert.equal(cull([RS.CULLMODE, CULL.NONE])[0], 'none');
    });

    test('ZENABLE, ZWRITEENABLE and ZFUNC become the depth test and writes', () => {
        const { context, items } = setup();
        const depth = (states: number[]) => {
            const state = draw(context, items, states).pipeline.depthStencil!;
            return [state.depthCompare, state.depthWriteEnabled];
        };
        // DirectX 7's defaults: on, written, LESSEQUAL
        assert.deepEqual(depth([]), ['less-equal', true]);
        const compares: [number, GPUCompareFunction][] = [
            [CMPFUNC.NEVER, 'never'],
            [CMPFUNC.LESS, 'less'],
            [CMPFUNC.EQUAL, 'equal'],
            [CMPFUNC.LESSEQUAL, 'less-equal'],
            [CMPFUNC.GREATER, 'greater'],
            [CMPFUNC.NOTEQUAL, 'not-equal'],
            [CMPFUNC.GREATEREQUAL, 'greater-equal'],
            [CMPFUNC.ALWAYS, 'always'],
        ];
        for (const [compare, name] of compares) assert.deepEqual(depth([RS.ZFUNC, compare]), [name, true]);
        assert.deepEqual(depth([RS.ZFUNC, CMPFUNC.GREATEREQUAL, RS.ZWRITEENABLE, 0]), ['greater-equal', false]);
        // D3DZB_USEW still tests depth
        assert.deepEqual(depth([RS.ZFUNC, CMPFUNC.LESSEQUAL, RS.ZENABLE, 2, RS.ZWRITEENABLE, 1]), ['less-equal', true]);
        // Without the Z test nothing is written either
        assert.deepEqual(depth([RS.ZENABLE, 0, RS.ZWRITEENABLE, 1]), ['always', false]);
    });

    test('draws without a Z buffer have no depth state', () => {
        const { context, items } = setup({ zbuffer: null });
        assert.equal(draw(context, items).pipeline.depthStencil, undefined);
    });

    test('pretransformed vertices span the render target with their own depth, the others the viewport and ZRANGE', () => {
        const { context, items } = setup();
        context.state.setViewport([8, 8, 32, 32]);
        context.state.setZRange([0.25, 0.75]);
        const pretransformed = draw(context, items);
        assert.deepEqual(pretransformed.viewport, [0, 0, 64, 64, 0, 1]);
        assert.deepEqual(pretransformed.scissor, [8, 8, 32, 32]);
        assert.deepEqual(draw(context, items, [], FVF.LVERTEX).viewport, [8, 8, 32, 32, 0.25, 0.75]);
    });

    test('palettes of 8 bit textures come from UPDATEPALETTE and SETPALETTE, red, green and blue', () => {
        const { surfaces, context } = setup();
        const level = { address: TEXTURE, pitch: 64, width: 64, height: 64 };
        assert.ok(surfaces.register(surfaceCommand(GPU_D3D_TEXTURE, GPU_FORMAT_P8, level)));
        const texture = surfaces.find(1, handle(TEXTURE))!.surface;
        const commands = new Commands()
            .op(OP.UPDATEPALETTE, 1)
            .u32(3)
            .u16(1)
            .u16(2)
            .u32(0x00ff0000)
            .u32(0x000000ff)
            .op(OP.SETPALETTE, 1)
            .u32(3)
            .u32(0)
            .u32(handle(TEXTURE));
        texture.cpuNewer = false;
        context.execute(commands.data, 0, 0, () => null);
        assert.equal(texture.palette, 3);
        assert.equal(texture.cpuNewer, true, 'the texels upload again with the palette');
        // PALETTEENTRY 1 is blue, 2 red; the texels decode to BGRA
        const texels = decode(GPU_FORMAT_P8, new Uint8Array([1, 2]), 2, 2, 1, surfaces.palette(texture));
        assert.deepEqual([...texels], [255, 0, 0, 255, 0, 0, 255, 255]);
        // Later updates reach the textures with the palette
        texture.cpuNewer = false;
        context.execute(
            new Commands().op(OP.UPDATEPALETTE, 1).u32(3).u16(0).u16(1).u32(0x0000ff00).data,
            0,
            0,
            () => null,
        );
        assert.equal(texture.cpuNewer, true);
        // The table keeps the entry's flags as alpha, which only alpha palettes use
        assert.deepEqual([...surfaces.palette(texture)!.subarray(0, 4)], [0, 255, 0, 0]);
    });

    test('palettes of DDRAWIPAL_ALPHA give their textures the alpha of their entries', () => {
        const { surfaces, context } = setup();
        const level = { address: TEXTURE, pitch: 64, width: 64, height: 64 };
        assert.ok(surfaces.register(surfaceCommand(GPU_D3D_TEXTURE, GPU_FORMAT_P8, level)));
        const texture = surfaces.find(1, handle(TEXTURE))!.surface;
        // A half transparent red entry, linked with the alpha flag
        const commands = new Commands()
            .op(OP.UPDATEPALETTE, 1)
            .u32(3)
            .u16(1)
            .u16(1)
            .u32(0x800000ff)
            .op(OP.SETPALETTE, 1)
            .u32(3)
            .u32(0x2000)
            .u32(handle(TEXTURE));
        context.execute(commands.data, 0, 0, () => null);
        assert.equal(texture.paletteAlpha, true);
        const texels = decode(GPU_FORMAT_P8, new Uint8Array([1]), 1, 1, 1, surfaces.palette(texture), null, true);
        assert.deepEqual([...texels], [0, 0, 255, 0x80]);
    });

    test('SETPALETTE preserves the palette of draws queued before it', () => {
        const { surfaces, context, backend } = setup();
        const level = { address: TEXTURE, pitch: 64, width: 64, height: 64 };
        assert.ok(surfaces.register(surfaceCommand(GPU_D3D_TEXTURE, GPU_FORMAT_P8, level)));
        const palettes: number[] = [];
        backend.render = (batch) => {
            for (const pass of batch.passes)
                for (const item of pass.items) if (item.type === 'draw') palettes.push(item.textures[0]!.palette);
        };
        const commands = new Commands()
            .states(RS.TEXTUREHANDLE, handle(TEXTURE), RS.TEXTUREMAPBLEND, TBLEND.MODULATE)
            .op(OP.SETPALETTE, 1)
            .u32(3)
            .u32(0)
            .u32(handle(TEXTURE))
            .op(OP.TRIANGLELIST, 1)
            .u16(0)
            .op(OP.SETPALETTE, 1)
            .u32(4)
            .u32(0)
            .u32(handle(TEXTURE))
            .op(OP.TRIANGLELIST, 1)
            .u16(0);
        const vertices = new Uint8Array(3 * 32);
        context.execute(commands.data, 0, FVF.TLVERTEX, (offset, length) => vertices.subarray(offset, offset + length));
        assert.deepEqual(palettes, [3, 4]);
    });

    test('DirectX 5 MODULATE takes the alpha of a texture with an alpha channel', () => {
        const { surfaces, context, items, batches } = setup();
        const stage0Alpha = (format: number, flags = 0) => {
            const level = { address: TEXTURE, pitch: 128, width: 64, height: 64 };
            assert.ok(surfaces.register(surfaceCommand(GPU_D3D_TEXTURE | flags, format, level)));
            const item = draw(context, items, [RS.TEXTUREHANDLE, handle(TEXTURE), RS.TEXTUREMAPBLEND, TBLEND.MODULATE]);
            assert.ok(item.textures[0]);
            const word = batches.at(-1)!.uniforms[item.uniform + STAGES + 1];
            return [word & 255, (word >> 8) & 255, (word >> 16) & 255];
        };
        assert.deepEqual(stage0Alpha(GPU_FORMAT_ARGB1555), [TOP.SELECTARG1, TA.TEXTURE, TA.DIFFUSE]);
        assert.deepEqual(stage0Alpha(GPU_FORMAT_RGB565), [TOP.SELECTARG2, TA.TEXTURE, TA.DIFFUSE]);
    });

    test('DirectX 5 MODULATE takes the diffuse alpha of a color keyed texture without an alpha channel', () => {
        const { surfaces, context, items, batches } = setup();
        const level = { address: TEXTURE, pitch: 128, width: 64, height: 64 };
        surfaces.register(surfaceCommand(GPU_D3D_TEXTURE | GPU_D3D_COLOR_KEY, GPU_FORMAT_RGB565, level));
        const item = draw(context, items, [RS.TEXTUREHANDLE, handle(TEXTURE), RS.TEXTUREMAPBLEND, TBLEND.MODULATE]);
        assert.equal(batches.at(-1)!.uniforms[item.uniform + STAGES + 1] & 255, TOP.SELECTARG2);
    });

    // The filters of stage 0's sampler for a texture with two mip levels after MAGFILTER, MINFILTER and MIPFILTER
    function filters(runtime: number, ...[mag, min, mip]: (number | null)[]) {
        const { surfaces, context, items } = setup({ runtime });
        const level = { address: TEXTURE, pitch: 128, width: 64, height: 64 };
        const small = { address: TEXTURE + 0x2000, pitch: 64, width: 32, height: 32 };
        assert.ok(surfaces.register(surfaceCommand(GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, level, [small])));
        const states = [
            [TSS.TEXTUREMAP, handle(TEXTURE)],
            [TSS.MAGFILTER, mag],
            [TSS.MINFILTER, min],
            [TSS.MIPFILTER, mip],
        ].filter(([, value]) => value !== null) as number[][];
        const commands = new Commands().op(OP.TEXTURESTAGESTATE, states.length);
        for (const [state, value] of states) commands.u16(0).u16(state).u32(value);
        context.execute(commands.data, 0, 0, () => null);
        const { magFilter, minFilter, mipmapFilter, lodMaxClamp } = draw(context, items).samplers[0].descriptor;
        return [magFilter, minFilter, lodMaxClamp === 0 ? 'none' : mipmapFilter];
    }

    test('DirectX 7 filters are D3DTFG, D3DTFN and D3DTFP values', () => {
        assert.deepEqual(filters(RUNTIME_DX7), ['nearest', 'nearest', 'none']);
        assert.deepEqual(filters(RUNTIME_DX7, 1, 1, 1), ['nearest', 'nearest', 'none']);
        assert.deepEqual(filters(RUNTIME_DX7, 2, 2, 2), ['linear', 'linear', 'nearest']);
        assert.deepEqual(filters(RUNTIME_DX7, 4, 1, 3), ['linear', 'nearest', 'linear']);
        // D3DTFG_ANISOTROPIC and D3DTFN_ANISOTROPIC make every filter linear
        assert.deepEqual(filters(RUNTIME_DX7, 5, 1, 1), ['linear', 'linear', 'none']);
        assert.deepEqual(filters(RUNTIME_DX7, 1, 3, 2), ['linear', 'linear', 'linear']);
    });

    test('DirectX 8 and later filters are D3DTEXF values, without a mip filter by default', () => {
        assert.deepEqual(filters(RUNTIME_DX8), ['nearest', 'nearest', 'none']);
        assert.deepEqual(filters(RUNTIME_DX8, 1, 1, 0), ['nearest', 'nearest', 'none']);
        assert.deepEqual(filters(RUNTIME_DX8, 1, 1, 1), ['nearest', 'nearest', 'nearest']);
        assert.deepEqual(filters(RUNTIME_DX8, 2, 2, 2), ['linear', 'linear', 'linear']);
        assert.deepEqual(filters(RUNTIME_DX8, 3, 1, 0), ['linear', 'linear', 'none']);
    });

    test('draws through the vertices one after another copy each vertex once', () => {
        // Like DrawPrimitiveUP through the runtime's vertex buffer: each triangle follows the one before
        const { context, batches } = setup();
        const commands = new Commands();
        for (let i = 0; i < 100; i++) commands.op(OP.TRIANGLELIST, 1).u16(i * 3);
        const vertices = new Uint8Array(300 * 32);
        context.execute(commands.data, 0, FVF.TLVERTEX, (offset, length) => vertices.slice(offset, offset + length));
        assert.equal(batches.length, 1);
        assert.equal(batches[0].vertices.length, 300 * 8);
    });

    test('a batch renders before a draw once it holds millions of words', () => {
        // Four draws of 120000 vertices of 8 words that overlap without one covering another
        const { context, batches, items } = setup();
        const commands = new Commands();
        for (let i = 0; i < 4; i++) commands.op(OP.TRIANGLELIST, 40000).u16(i * 3000);
        const vertices = new Uint8Array(130000 * 32);
        context.execute(commands.data, 0, FVF.TLVERTEX, (offset, length) => vertices.slice(offset, offset + length));
        assert.deepEqual(
            batches.map((batch) => batch.vertices.length),
            [3 * 120000 * 8, 120000 * 8],
        );
        assert.equal(items().length, 4);
    });

    test('a saved session keeps the runtime, older sessions are DirectX 7', () => {
        const { surfaces, backend, context } = setup({ runtime: RUNTIME_DX8 });
        assert.equal(Context.from(context.snapshot(), backend, surfaces).runtime, RUNTIME_DX8);
        const { runtime: _, ...old } = context.snapshot();
        assert.equal(Context.from(old as ReturnType<Context['snapshot']>, backend, surfaces).runtime, RUNTIME_DX7);
    });
});
