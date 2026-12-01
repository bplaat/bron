/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The Direct3D host on the browser's WebGPU or WebGL2, as ?backend= names it, for render.spec.ts: DrawPrimitives2
// buffers from guest memory into a render target in VRAM, read back through the access fences like the driver waits
// for them

import type { Backend } from '../src/gpu/d3d/backends/backend.ts';
import { WebGlBackend } from '../src/gpu/d3d/backends/webgl/backend.ts';
import { requestDevice, WebGpuBackend } from '../src/gpu/d3d/backends/webgpu/backend.ts';
import { D3dHost } from '../src/gpu/d3d/host.ts';
import * as P from '../src/gpu/protocol.ts';
import { d3dCpu, surfaceCommand } from '../test/gpu/d3d/helpers.ts';
import { PITCH, SIZE, TARGET, TEXTURE, ZBUFFER, type D3dPage } from './render-target.ts';

const [COMMANDS, VERTICES] = [0x1000, 0x8000];

async function open(name: string | null): Promise<Backend | null> {
    if (name === 'WebGL2') return WebGlBackend.create();
    const device = name === 'WebGPU' ? await requestDevice() : null;
    return device && new WebGpuBackend(device);
}

const backend = await open(new URLSearchParams(location.search).get('backend'));
const cpu = d3dCpu(1 << 20, 1 << 20);
const vram = cpu.devices.vga.svga_memory;
const host = new D3dHost(cpu);
const results: number[] = [];
const run = (words: number[] | Uint32Array) =>
    host.execute(new Uint32Array(words), (i, value) => ((results[i] = value), true));

if (backend) {
    host.enable(backend);
    const surface = (flags: number, format: number, address: number, pitch: number, width = SIZE) =>
        run(surfaceCommand(flags, format, { address, pitch, width, height: width }));
    surface(P.GPU_D3D_RENDER_TARGET, P.GPU_FORMAT_XRGB8888, TARGET - 1, PITCH);
    surface(P.GPU_D3D_Z_BUFFER, P.GPU_FORMAT_Z16, ZBUFFER - 1, SIZE * 2);
    // A 2x2 texture: blue, white, white, blue
    vram.set([255, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 255], TEXTURE - 1);
    surface(P.GPU_D3D_TEXTURE, P.GPU_FORMAT_ARGB8888, TEXTURE - 1, 8, 2);
    run([P.GPU_OP_D3D_CONTEXT, 7, 1, 99, TARGET, ZBUFFER]);
}

const d3d: D3dPage = {
    backend: backend?.name ?? null,
    async draw(commands, fvf, vertices, count) {
        cpu.mem8.set(commands, COMMANDS);
        cpu.mem8.set(vertices, VERTICES);
        const status = run([P.GPU_OP_D3D_DRAW, 7, 0, fvf, COMMANDS, commands.length, VERTICES, count, 0, 0]);
        if (status !== P.V86_GPU_DONE) throw new Error(`error at ${results[P.D3D_DRAW_ERROR]}`);
        run([P.GPU_OP_D3D_ACCESS, 0, PITCH, 0, 0, SIZE, PITCH]);
        while (!host.surfaces.fenceDone(results[P.D3D_ACCESS_FENCE]))
            await new Promise((resolve) => setTimeout(resolve, 5));
        const pixels = [];
        for (let i = TARGET - 1; i < TARGET - 1 + SIZE * PITCH; i += 4)
            pixels.push((vram[i + 2] << 16) | (vram[i + 1] << 8) | vram[i]);
        return pixels;
    },
};
Object.assign(window, { d3d });
