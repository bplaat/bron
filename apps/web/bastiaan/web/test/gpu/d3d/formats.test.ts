/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The Direct3D surface formats: decoding to BGRA with color keys, fill values and encoding back

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { decode, decodePixel, encode, spanBytes } from '../../../src/gpu/d3d/formats.ts';
import {
    GPU_FORMAT_ARGB1555,
    GPU_FORMAT_ARGB4444,
    GPU_FORMAT_ARGB8888,
    GPU_FORMAT_DXT1,
    GPU_FORMAT_RGB565,
    GPU_FORMAT_XRGB1555,
    GPU_FORMAT_XRGB8888,
} from '../../../src/gpu/protocol.ts';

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
