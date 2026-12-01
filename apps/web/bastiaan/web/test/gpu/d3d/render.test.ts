/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The Direct3D host rendering with Dawn, the WebGPU of the webgpu package: DrawPrimitives2 buffers from guest memory
// into a render target in VRAM, read back through the access fences like the driver waits for them

import assert from 'node:assert/strict';
import { after, before, describe, test } from 'node:test';
import { create } from 'webgpu';
import { OP } from '../../../src/gpu/d3d/dp2.ts';
import { D3dHost } from '../../../src/gpu/d3d/host.ts';
import { RS, TSS } from '../../../src/gpu/d3d/state.ts';
import { requestDevice, WebGpuBackend } from '../../../src/gpu/d3d/backends/webgpu/backend.ts';
import * as P from '../../../src/gpu/protocol.ts';
import { Commands, d3dCpu, surfaceCommand } from './helpers.ts';

const SIZE = 64;
const PITCH = SIZE * 4;
// The handles of the surfaces, which surfaceCommand gives their address plus one
const [TARGET, ZBUFFER, TEXTURE] = [0x1, 0x10001, 0x30001];
const [COMMANDS, VERTICES] = [0x1000, 0x8000];

describe('Direct3D rendering', () => {
    const cpu = d3dCpu(1 << 20, 1 << 20);
    const { mem8 } = cpu;
    const vram = cpu.devices.vga.svga_memory;
    const host = new D3dHost(cpu);
    // Dawn lives as long as its GPU object is referenced, devices of a collected one crash
    const gpu = create([]);
    let device: GPUDevice | null;
    const results: number[] = [];
    const run = (words: number[]) => host.execute(new Uint32Array(words), (i, v) => ((results[i] = v), true));

    before(async () => {
        device = await requestDevice(gpu);
        if (!device) return;
        host.enable(new WebGpuBackend(device));
        const surface = (flags: number, format: number, address: number, pitch: number, width = SIZE) =>
            host.execute(surfaceCommand(flags, format, { address, pitch, width, height: width }), () => true);
        surface(P.GPU_D3D_RENDER_TARGET, P.GPU_FORMAT_XRGB8888, TARGET - 1, PITCH);
        surface(P.GPU_D3D_Z_BUFFER, P.GPU_FORMAT_Z16, ZBUFFER - 1, SIZE * 2);
        // A 2x2 texture: blue, white, white, blue
        vram.set([255, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 255], TEXTURE - 1);
        surface(P.GPU_D3D_TEXTURE, P.GPU_FORMAT_ARGB8888, TEXTURE - 1, 8, 2);
        run([P.GPU_OP_D3D_CONTEXT, 7, 1, 99, TARGET, ZBUFFER]);
    });

    after(() => device?.destroy());

    // Draws a buffer, then waits for the target in VRAM like a lock does
    async function draw(commands: Commands, fvf: number, vertices: Commands, count: number) {
        mem8.set(commands.bytes, COMMANDS);
        mem8.set(vertices.bytes, VERTICES);
        const status = run([P.GPU_OP_D3D_DRAW, 7, 0, fvf, COMMANDS, commands.bytes.length, VERTICES, count, 0, 0]);
        assert.equal(status, P.V86_GPU_DONE, `error at ${results[P.D3D_DRAW_ERROR]}`);
        run([P.GPU_OP_D3D_ACCESS, 0, PITCH, 0, 0, SIZE, PITCH]);
        while (!host.surfaces.fenceDone(results[P.D3D_ACCESS_FENCE]))
            await new Promise((resolve) => setTimeout(resolve, 5));
    }
    const pixel = (x: number, y: number) =>
        (vram[y * PITCH + x * 4 + 2] << 16) | (vram[y * PITCH + x * 4 + 1] << 8) | vram[y * PITCH + x * 4];

    test('pretransformed triangles are culled by their winding on the screen', async (t) => {
        if (!device) return t.skip('no WebGPU adapter');
        const vertices = new Commands();
        const v = (x: number, y: number, color: number) => vertices.f32(x, y, 0.5, 1).u32(color);
        // Clockwise stays with CULL_CCW, counter-clockwise goes
        v(4, 4, 0xffff0000);
        v(40, 4, 0xffff0000);
        v(4, 40, 0xffff0000);
        v(60, 60, 0xff00ff00);
        v(60, 24, 0xff00ff00);
        v(24, 60, 0xff00ff00);
        const commands = new Commands()
            .clear(0xff102030, SIZE, SIZE)
            .states(RS.LIGHTING, 0, RS.CULLMODE, 3)
            .op(OP.TRIANGLELIST, 2)
            .u16(0);
        await draw(commands, 0x4 | 0x40, vertices, 6);
        assert.equal(pixel(1, 63), 0x102030);
        assert.equal(pixel(8, 8), 0xff0000);
        assert.equal(pixel(55, 55), 0x102030);
    });

    test('lit, textured and depth tested vertices go through the transforms', async (t) => {
        if (!device) return t.skip('no WebGPU adapter');
        const commands = new Commands().clear(0xff000000, SIZE, SIZE);
        for (const type of [1, 2, 3])
            commands.op(OP.SETTRANSFORM, 1).u32(type).f32(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
        // A grey material lit straight on by a white directional light, the texture modulates it
        commands.op(OP.SETMATERIAL, 1).f32(0.5, 0.5, 0.5, 1, ...new Array(13).fill(0));
        commands
            .op(OP.SETLIGHT, 2)
            .u32(0)
            .u32(2)
            .u32(3)
            .f32(1, 1, 1, 1, ...new Array(8).fill(0), 0, 0, 0, 0, 0, 1, 100, 1, 1, 0, 0, 0, 0);
        commands.u32(0).u32(0);
        commands.states(RS.LIGHTING, 1, RS.CULLMODE, 1, RS.DIFFUSEMATERIALSOURCE, 0, RS.ZENABLE, 1);
        commands.op(OP.TEXTURESTAGESTATE, 1).u16(0).u16(TSS.TEXTUREMAP).u32(TEXTURE);
        // A full screen quad at depth 0.5, then a red one behind it at 0.7
        commands.op(OP.TRIANGLESTRIP, 2).u16(0).op(OP.TRIANGLESTRIP, 2).u16(4);
        const vertices = new Commands();
        const v = (x: number, y: number, z: number, color: number, u: number, w: number) =>
            vertices.f32(x, y, z, 0, 0, -1).u32(color).f32(u, w);
        for (const [z, color] of [
            [0.5, 0xffffffff],
            [0.7, 0xffff0000],
        ])
            for (const [x, y, u, w] of [
                [-1, 1, 0, 0],
                [1, 1, 1, 0],
                [-1, -1, 0, 1],
                [1, -1, 1, 1],
            ])
                v(x, y, z, color, u, w);
        await draw(commands, 0x2 | 0x10 | 0x40 | 0x100, vertices, 8);
        assert.equal(pixel(48, 8), 0x808080, 'white texel times the grey light');
        assert.equal(pixel(48, 48), 0x000080, 'blue texel times the grey light');
    });

    test('DirectX 8 streams step by their stride, not by what the declaration reads', async (t) => {
        if (!device) return t.skip('no WebGPU adapter');
        const SHADER = 3;
        // Stream 0: the position and diffuse color, then a dword the declaration skips over by its stride
        const declaration = [1 << 29, (2 << 29) | (2 << 16), (2 << 29) | (4 << 16) | 5, 0xffffffff];
        const commands = new Commands().clear(0xff000000, SIZE, SIZE);
        commands
            .op(OP.CREATEVERTEXSHADER, 1)
            .u32(SHADER)
            .u32(declaration.length * 4)
            .u32(0);
        for (const token of declaration) commands.u32(token);
        commands.op(OP.SETVERTEXSHADER, 1).u32(SHADER);
        commands.op(OP.SETSTREAMSOURCEUM, 1).u32(0).u32(20);
        commands.states(RS.LIGHTING, 0, RS.CULLMODE, 1, RS.ZENABLE, 0);
        commands.op(OP.TEXTURESTAGESTATE, 1).u16(0).u16(TSS.TEXTUREMAP).u32(0);
        commands.op(OP.DRAWPRIMITIVE, 1).u32(4).u32(0).u32(1);
        const vertices = new Commands();
        for (const [x, y] of [
            [-1, 1],
            [3, 1],
            [-1, -3],
        ])
            vertices.f32(x, y, 0.5).u32(0xff00ff00).u32(0xdeadbeef);
        await draw(commands, 0, vertices, 3);
        assert.equal(pixel(32, 32), 0x00ff00);
        assert.equal(pixel(63, 63), 0x00ff00);
    });
});
