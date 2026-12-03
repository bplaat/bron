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
import { fromJson, replay } from '../src/gpu/d3d/capture.ts';
import { bytesPerPixel, decodePixel } from '../src/gpu/d3d/formats.ts';
import { D3dHost } from '../src/gpu/d3d/host.ts';
import * as P from '../src/gpu/protocol.ts';
import { d3dCpu, surfaceCommand } from '../test/gpu/d3d/helpers.ts';
import { PITCH, SIZE, TARGET, TARGET16, TEXTURE, ZBUFFER, type D3dPage } from './render-target.ts';

const [COMMANDS, VERTICES] = [0x1000, 0x8000];
// Where the textures of texture() go in VRAM, each in a slot of its own
const [TEXTURES, TEXTURE_SLOT] = [0x40000, 0x4000];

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
const execute = (on: D3dHost, words: number[] | Uint32Array) =>
    on.execute(new Uint32Array(words), (i, value) => ((results[i] = value), true));
const run = (words: number[] | Uint32Array) => execute(host, words);

// Reads `rows` rows of `rowBytes` at `address` in VRAM back like a lock does, waiting on the access fence
async function readBack(on: D3dHost, address: number, rowBytes: number, rows: number, pitch: number) {
    execute(on, [P.GPU_OP_D3D_ACCESS, address, rowBytes, 0, 0, rows, pitch]);
    while (!on.surfaces.fenceDone(results[P.D3D_ACCESS_FENCE])) await new Promise((resolve) => setTimeout(resolve, 5));
    return on.surfaces.cpu.devices.vga.svga_memory;
}

// The pixels of a format at `address` as 0xRRGGBB, row by row
function decodeRows(vram: Uint8Array, format: number, address: number, width: number, height: number, pitch: number) {
    const size = bytesPerPixel(format);
    const pixels = [];
    for (let y = 0; y < height; y++)
        for (let x = 0; x < width; x++) {
            const i = address + y * pitch + x * size;
            const value =
                size === 4 ? vram[i] | (vram[i + 1] << 8) | (vram[i + 2] << 16) : vram[i] | (vram[i + 1] << 8);
            const [b, g, r] = decodePixel(format, value);
            pixels.push((r << 16) | (g << 8) | b);
        }
    return pixels;
}
const surface = (flags: number, format: number, address: number, pitch: number, width = SIZE, height = width) =>
    run(surfaceCommand(flags, format, { address, pitch, width, height }));
// The render targets by handle: their format and pitch
const targets = new Map([
    [TARGET, { format: P.GPU_FORMAT_XRGB8888, pitch: PITCH }],
    [TARGET16, { format: P.GPU_FORMAT_RGB565, pitch: SIZE * 2 }],
]);
let textures = 0;

if (backend) {
    host.enable(backend);
    for (const [handle, { format, pitch }] of targets) surface(P.GPU_D3D_RENDER_TARGET, format, handle - 1, pitch);
    surface(P.GPU_D3D_Z_BUFFER, P.GPU_FORMAT_Z16, ZBUFFER - 1, SIZE * 2);
    // A 2x2 texture: blue, white, white, blue
    vram.set([255, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 255], TEXTURE - 1);
    surface(P.GPU_D3D_TEXTURE, P.GPU_FORMAT_ARGB8888, TEXTURE - 1, 8, 2);
    run([P.GPU_OP_D3D_CONTEXT, 7, 1, 99, TARGET, ZBUFFER]);
}

const d3d: D3dPage = {
    backend: backend?.name ?? null,
    texture(format, width, height, bytes, colorKey) {
        const address = TEXTURES + textures++ * TEXTURE_SLOT;
        vram.set(bytes, address);
        const flags = P.GPU_D3D_TEXTURE | (colorKey === undefined ? 0 : P.GPU_D3D_COLOR_KEY);
        const level = { address, pitch: bytes.length / height, width, height };
        const words = surfaceCommand(flags, format, level);
        words[11] = colorKey ?? 0;
        if (run(words) !== P.V86_GPU_DONE) throw new Error(`texture of format ${format} not registered`);
        return address + 1;
    },
    cubeTexture(colors) {
        const base = TEXTURES + textures++ * TEXTURE_SLOT;
        const [first, ...more] = colors.map((color, i) => {
            const address = base + i * 4;
            new DataView(vram.buffer, vram.byteOffset + address, 4).setUint32(0, color, true);
            return { address, pitch: 4, width: 1, height: 1 };
        });
        const words = surfaceCommand(P.GPU_D3D_TEXTURE | P.GPU_D3D_CUBE, P.GPU_FORMAT_XRGB8888, first, more);
        if (run(words) !== P.V86_GPU_DONE) throw new Error('cube texture not registered');
        return base + 1;
    },
    async draw(commands, fvf, vertices, count, target = TARGET) {
        cpu.mem8.set(commands, COMMANDS);
        cpu.mem8.set(vertices, VERTICES);
        const status = run([P.GPU_OP_D3D_DRAW, 7, 0, fvf, COMMANDS, commands.length, VERTICES, count, 0, 0]);
        if (status !== P.V86_GPU_DONE) throw new Error(`error at ${results[P.D3D_DRAW_ERROR]}`);
        const { format, pitch } = targets.get(target)!;
        return decodeRows(await readBack(host, target - 1, pitch, SIZE, pitch), format, target - 1, SIZE, SIZE, pitch);
    },
    async replay(json) {
        const replayed = replay(fromJson(json), backend!);
        const context = [...replayed.contexts.values()].at(-1)!;
        const target = replayed.surfaces.find(context.local, context.target)!.surface;
        const { address, pitch, width, height } = target.levels[0];
        const vram = await readBack(replayed, address, width * bytesPerPixel(target.format), height, pitch);
        return { width, pixels: decodeRows(vram, target.format, address, width, height, pitch) };
    },
};
Object.assign(window, { d3d });
