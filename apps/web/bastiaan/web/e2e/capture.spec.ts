/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The captures of the conformance test (winxp-image/gpu-test.mjs --capture) replayed on every backend: what XP's
// runtime sent for a case renders what the case expects, without the guest

import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { expect, test } from '@playwright/test';
import { BACKENDS, open } from './backends.ts';

const CAPTURES = path.join(import.meta.dirname, '../test/gpu/d3d/captures');
const BACKGROUND = 0x204060;

// Per capture the pixels its case checks as x, y and 0xRRGGBB, and the tolerance per channel of its target's depth
type Case = { tolerance: number; pixels: [number, number, number][] };

const RETAINED: Case = {
    tolerance: 24,
    pixels: [
        [21, 21, 0x940000],
        [43, 21, 0x009400],
        [21, 43, 0x000094],
        [43, 43, 0x949400],
        [4, 4, BACKGROUND],
    ],
};

const CASES: Record<string, Case> = {
    'd3d3-execute': {
        tolerance: 24,
        pixels: [
            [32, 32, 0xbfbfbf],
            [4, 4, BACKGROUND],
        ],
    },
    'd3d3-retained': RETAINED,
    'd3d5-retained': RETAINED,
    'd3d6-retained': RETAINED,
    'd3d5-wrap': {
        tolerance: 10,
        pixels: [
            [16, 16, 0x00ff00],
            [48, 48, 0xff0000],
        ],
    },
    // A palettized texture of red, green, blue and yellow quadrants through TEXTUREHANDLE, at 16 bpp
    'd3d6-texturehandle': {
        tolerance: 10,
        pixels: [
            [16, 16, 0xff0000],
            [48, 16, 0x00ff00],
            [16, 48, 0x0000ff],
            [48, 48, 0xffff00],
        ],
    },
    'd3d8-state-transform': {
        tolerance: 10,
        pixels: [
            [28, 32, 0xffffff],
            [44, 32, BACKGROUND],
        ],
    },
    // A red quad writes stencil 1 over the left half, a green quad shows only where the stencil equals 1, at 32 bpp
    'd3d8-stencil': {
        tolerance: 4,
        pixels: [
            [16, 32, 0x00ff00],
            [48, 32, BACKGROUND],
        ],
    },
};

const hex = (color: number) => color.toString(16).padStart(6, '0');

for (const backend of BACKENDS) {
    test.describe(`Direct3D captures replayed with ${backend}`, () => {
        test.beforeEach(async ({ page }) => {
            // Without a GPU WebGPU runs on SwiftShader, which takes 20 to 30 seconds to compile a replay's pipelines
            test.slow(backend === 'WebGPU');
            test.skip((await open(page, backend)) === null, `no ${backend} in this browser`);
        });

        for (const [name, { tolerance, pixels }] of Object.entries(CASES)) {
            test(name, async ({ page }) => {
                const file = path.join(CAPTURES, `${name}.json.gz`);
                const json = zlib.gunzipSync(fs.readFileSync(file)).toString();
                const { width, pixels: shown } = await page.evaluate((text) => window.d3d!.replay(text), json);
                for (const [x, y, expected] of pixels) {
                    const actual = shown[y * width + x];
                    const near = [16, 8, 0].every(
                        (shift) => Math.abs(((actual >> shift) & 255) - ((expected >> shift) & 255)) <= tolerance,
                    );
                    expect(near ? hex(expected) : hex(actual), `pixel ${x},${y}`).toBe(hex(expected));
                }
            });
        }
    });
}
