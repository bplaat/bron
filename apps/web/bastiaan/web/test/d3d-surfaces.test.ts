/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The Direct3D surfaces without WebGPU: fill colors, color keys, registration limits and which writes reach which
// surface's levels and cube faces

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { decode, decodePixel } from '../src/gpu/d3d/formats.ts';
import { Surfaces } from '../src/gpu/d3d/surfaces.ts';
import {
    D3D_SURFACE_HEADER_WORDS,
    GPU_D3D_CUBE,
    GPU_D3D_TEXTURE,
    GPU_FORMAT_ARGB1555,
    GPU_FORMAT_ARGB4444,
    GPU_FORMAT_ARGB8888,
    GPU_FORMAT_RGB565,
    GPU_FORMAT_XRGB1555,
    GPU_FORMAT_XRGB8888,
    GPU_OP_D3D_SURFACE,
    GPU_SURFACE_VRAM,
} from '../src/gpu/protocol.ts';

const VRAM = 1 << 20;

function surfaces() {
    return new Surfaces({
        mem8: new Uint8Array(4096),
        cr: new Int32Array(8),
        devices: { vga: { svga_memory: new Uint8Array(VRAM) } },
        svga_mark_dirty() {},
    });
}

// GPU_OP_D3D_SURFACE of a VRAM surface: the first level, then the others as [address, pitch, width, height]. Handles
// and surface locals follow the addresses, so surfaces don't replace each other.
function register(
    target: Surfaces,
    flags: number,
    format: number,
    [address, pitch, width, height]: number[],
    more: number[][] = [],
) {
    const id = address + 1;
    const header = [GPU_OP_D3D_SURFACE, 1, id, id, flags, format, width, height, GPU_SURFACE_VRAM, address, pitch, 0];
    const levels = more.flatMap(([a, p, w, h]) => [a + 1, a + 1, a, p, w, h]);
    const words = new Uint32Array([...header, more.length, ...levels]);
    assert.equal(header.length + 1, D3D_SURFACE_HEADER_WORDS);
    return target.register(words);
}

describe('Direct3D fill colors', () => {
    test('a fill value is decoded in the surface format with its alpha', () => {
        assert.deepEqual([...decodePixel(GPU_FORMAT_RGB565, 0xf800)], [0, 0, 255, 255]);
        assert.deepEqual([...decodePixel(GPU_FORMAT_XRGB1555, 0x7c00)], [0, 0, 255, 255]);
        assert.deepEqual([...decodePixel(GPU_FORMAT_ARGB1555, 0x001f)], [255, 0, 0, 0]);
        assert.deepEqual([...decodePixel(GPU_FORMAT_ARGB4444, 0x80f0)], [0, 255, 0, 136]);
        assert.deepEqual([...decodePixel(GPU_FORMAT_ARGB8888, 0x40112233)], [0x33, 0x22, 0x11, 0x40]);
        assert.deepEqual([...decodePixel(GPU_FORMAT_XRGB8888, 0x00112233)], [0x33, 0x22, 0x11, 255]);
    });
});

describe('Direct3D color keys', () => {
    test('keys compare the color bits, not the unused or alpha ones', () => {
        const xrgb = new Uint8Array(new Uint32Array([0xff00ff00, 0xff0000ff]).buffer);
        const keyed = decode(GPU_FORMAT_XRGB8888, xrgb, 8, 2, 1, null, 0x0000ff00);
        assert.deepEqual([keyed[3], keyed[7]], [0, 255]);
        const xrgb1555 = new Uint8Array(new Uint16Array([0x801f, 0x001f, 0x03e0]).buffer);
        const keyed16 = decode(GPU_FORMAT_XRGB1555, xrgb1555, 6, 3, 1, null, 0x001f);
        assert.deepEqual([keyed16[3], keyed16[7], keyed16[11]], [0, 0, 255]);
        assert.equal(decode(GPU_FORMAT_ARGB1555, xrgb1555, 6, 3, 1, null, 0x801f)[7], 0);
    });
});

describe('Direct3D surfaces', () => {
    test('a VM reset releases surfaces and their guest handles', () => {
        const target = surfaces();
        assert.ok(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_XRGB8888, [0, 16, 4, 4]));
        target.palettes.set('1:1', new Uint8Array(4));
        const [surface] = target.all;
        let destroyed = false;
        surface.texture = {
            destroy() {
                destroyed = true;
            },
        } as GPUTexture;

        target.clear();

        assert.ok(destroyed);
        assert.equal(target.all.size, 0);
        assert.equal(target.palettes.size, 0);
        assert.equal(target.find(1, 1), undefined);
        assert.ok(register(target, GPU_D3D_TEXTURE, GPU_FORMAT_XRGB8888, [0, 16, 4, 4]));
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
