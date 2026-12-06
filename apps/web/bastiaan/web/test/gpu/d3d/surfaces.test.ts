/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The Direct3D surfaces without WebGPU: heap overlaps, registration limits, which writes reach which surface's
// levels and cube faces, and releasing them

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import type { Backend, Pixels } from '../../../src/gpu/d3d/backends/backend.ts';
import { overlaps, Surfaces } from '../../../src/gpu/d3d/surfaces.ts';
import {
    D3D_SURFACE_HEADER_WORDS,
    GPU_D3D_CUBE,
    GPU_D3D_RENDER_TARGET,
    GPU_D3D_TEXTURE,
    GPU_FORMAT_ARGB8888,
    GPU_FORMAT_P8,
    GPU_FORMAT_RGB565,
    GPU_FORMAT_XRGB8888,
} from '../../../src/gpu/protocol.ts';
import { d3dCpu, surfaceCommand } from './helpers.ts';

const VRAM = 1 << 20;

const surfaces = () => new Surfaces(d3dCpu(VRAM));
const level = ([address, pitch, width, height]: number[]) => ({ address, pitch, width, height });
const register = (target: Surfaces, flags: number, format: number, first: number[], more: number[][] = []) =>
    target.register(surfaceCommand(flags, format, level(first), more.map(level)));

describe('Direct3D surfaces', () => {
    const area = (address: number, rowBytes: number, rows: number) => ({ address, rowBytes, rows, pitch: 4096 });

    test('an access waits for all its readbacks when the latest finishes first', async () => {
        const target = surfaces();
        const finish: (() => void)[] = [];
        target.backend = {
            read(surface: { width: number }, store: (pixels: Pixels) => void) {
                return new Promise<void>((resolve) =>
                    finish.push(() => {
                        store({ data: new Uint8Array(surface.width * 4).fill(255), bytesPerRow: surface.width * 4 });
                        resolve();
                    }),
                );
            },
        } as unknown as Backend;
        for (const address of [0, 16]) {
            assert.ok(register(target, GPU_D3D_RENDER_TARGET, GPU_FORMAT_XRGB8888, [address, 16, 4, 1]));
        }
        for (const surface of target.all) {
            surface.texture = {};
            surface.gpuNewer = true;
        }
        const fence = target.access(area(0, 32, 1), false);
        assert.equal(finish.length, 2);
        finish[1]();
        await new Promise<void>((resolve) => setImmediate(resolve));
        assert.equal(target.fenceDone(fence), false);
        finish[0]();
        await target.settle();
        assert.equal(target.fenceDone(fence), true);
    });

    test('keyed and ordinary GPU copies keep their own alpha across uploads', () => {
        const target = surfaces();
        const uploads: number[] = [];
        const vram = target.cpu.devices.vga.svga_memory;
        vram.set([0x33, 0x22, 0x11, 0x80]);
        assert.ok(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_ARGB8888, [0, 4, 1, 1]));
        target.colorKey(1, 0x80112233);
        const [surface] = target.all;
        target.backend = {
            createTexture(surface: { texture: object | null }) {
                surface.texture = {};
            },
            write(_surface: unknown, _mip: number, _face: number, pixels: Uint8Array) {
                uploads.push(pixels[3]);
            },
        } as unknown as Backend;
        const plain = target.gpuTexture(surface);
        const keyed = target.gpuTexture(surface, true);
        assert.notEqual(plain, keyed);
        assert.deepEqual(uploads, [128, 0]);
        vram[3] = 255;
        vram[2] ^= 1;
        target.cpuWrote(area(0, 4, 1));
        assert.equal(target.gpuTexture(surface, true), keyed);
        assert.equal(target.gpuTexture(surface), plain);
        assert.deepEqual(uploads, [128, 0, 255, 255]);
        // What the GPU rendered last isn't in the memory the mask decodes
        surface.gpuNewer = true;
        assert.equal(target.gpuTexture(surface, true), null);
        assert.equal(target.gpuTexture(surface), plain);
    });

    test('an older readback cannot overwrite a newer copy of the same surface', async () => {
        const target = surfaces();
        const pending: ((color: number) => void)[] = [];
        target.backend = {
            read(_surface: unknown, store: (pixels: Pixels) => void) {
                return new Promise<void>((resolve) =>
                    pending.push((color) => {
                        store({ data: new Uint8Array([color, 0, 0, 255]), bytesPerRow: 4 });
                        resolve();
                    }),
                );
            },
        } as unknown as Backend;
        assert.ok(register(target, GPU_D3D_RENDER_TARGET, GPU_FORMAT_XRGB8888, [0, 4, 1, 1]));
        const [surface] = target.all;
        surface.texture = {};
        surface.gpuNewer = true;
        target.access(area(0, 4, 1), false);
        surface.gpuNewer = true;
        target.access(area(0, 4, 1), false);
        pending[1](2);
        pending[0](1);
        await target.settle();
        assert.equal(target.cpu.devices.vga.svga_memory[0], 2);
    });

    test('registrations carry the header the driver writes', () => {
        assert.equal(
            surfaceCommand(GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, level([0, 8, 4, 4])).length,
            D3D_SURFACE_HEADER_WORDS,
        );
    });

    test('neighbors in the same rows do not overlap', () => {
        assert.equal(overlaps(area(0, 256, 64), area(256, 256, 64)), false);
        assert.equal(overlaps(area(0, 256, 64), area(255, 256, 64)), true);
        assert.equal(overlaps(area(0, 256, 64), area(64 * 4096, 256, 8)), false);
        assert.equal(overlaps(area(0, 256, 64), area(63 * 4096 + 100, 16, 1)), true);
        // Linear buffers cover whole rows of the heap
        assert.equal(overlaps(area(0, 256, 64), { address: 1000, rowBytes: 4096, rows: 1, pitch: 4096 }), true);
    });

    test('clearing releases surfaces, their textures and guest handles', () => {
        const target = surfaces();
        assert.ok(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_XRGB8888, [0, 16, 4, 4]));
        target.palettes.set('1:1', new Uint8Array(4));
        const [surface] = target.all;
        let destroyed = false;
        surface.texture = {};
        target.backend = {
            destroyTexture() {
                destroyed = true;
            },
        } as unknown as Backend;

        target.clear();

        assert.ok(destroyed);
        assert.equal(target.all.size, 0);
        assert.equal(target.palettes.size, 0);
        assert.equal(target.find(1, 1), undefined);
        assert.ok(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_XRGB8888, [0, 16, 4, 4]));
    });

    test('a surface registered again keeps its palette, also under the handle of another', () => {
        const target = surfaces();
        // Handle 1 and 2 on DirectDraw surfaces 10 and 20, like a texture and the copy it loads into
        const texture = (handle: number, slocal: number) => {
            const words = surfaceCommand(GPU_D3D_TEXTURE, GPU_FORMAT_P8, level([0, 8, 8, 8]));
            [words[2], words[3]] = [handle, slocal];
            return target.register(words);
        };
        assert.ok(texture(1, 10));
        assert.ok(texture(2, 20));
        target.find(1, 2)!.surface.palette = 7;
        // The runtime swaps their handles
        assert.ok(texture(1, 20));
        assert.ok(texture(2, 10));
        assert.equal(target.find(1, 1)?.surface.palette, 7);
        assert.equal(target.find(1, 2)?.surface.palette, 0);
    });

    test('sizes beyond the limits or the VRAM are refused', () => {
        const target = surfaces();
        assert.equal(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, [0, 512, 256, 256]), true);
        assert.equal(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, [0, 16384, 8192, 2]), false);
        assert.equal(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, [VRAM - 512, 512, 256, 2]), false);
        assert.equal(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, [0, 8, 4, 4], [[VRAM, 4, 2, 2]]), false);
    });

    test('writes reach the mip levels and cube faces they overlap', () => {
        const target = surfaces();
        // A 4x4 texture at 0 with its 2x2 level at 4096, and a cube of six 2x2 faces from 8192 on
        assert.ok(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_XRGB8888, [0, 16, 4, 4], [[4096, 8, 2, 2]]));
        const faces = Array.from({ length: 5 }, (_, i) => [8192 + (i + 1) * 64, 8, 2, 2]);
        assert.ok(register(target, GPU_D3D_TEXTURE | GPU_D3D_CUBE, GPU_FORMAT_XRGB8888, [8192, 8, 2, 2], faces));
        const [texture, cube] = [...target.all];
        assert.equal(cube.faces, 6);
        assert.equal(cube.mips, 1);

        const written = (address: number) => {
            for (const surface of target.all) [surface.cpuNewer, surface.writes] = [false, 0];
            target.cpuWrote({ address, rowBytes: 4, rows: 1, pitch: 4 });
            return [texture.writes, cube.writes];
        };
        assert.deepEqual(written(4096 + 12), [1, 0]);
        assert.deepEqual(written(8192 + 5 * 64 + 8), [0, 1]);
        assert.deepEqual(written(2048), [0, 0]);
        // Just after the last row of the 4x4 level
        assert.deepEqual(written(16 * 4), [0, 0]);
    });
});
