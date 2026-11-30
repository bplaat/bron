/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Surfaces of the 2D engine and their pixels, shared by the blit and device tests

import type { Rect, Surface } from '../../src/gpu/blit.ts';

export const VRAM = 0;
export const GUEST = 1;

export const surface = (
    kind: number,
    address: number,
    width: number,
    height: number,
    bpp: number,
    pitch?: number,
): Surface => ({
    kind,
    address,
    pitch: pitch ?? Math.ceil((width * bpp) / 32) * 4,
    bpp,
    width,
    height,
});

export const rect = (left: number, top: number, right: number, bottom: number): Rect => ({
    left,
    top,
    right,
    bottom,
});

// Pixels of a surface as numbers, row after row
export function pixels(bytes: Uint8Array, s: Surface) {
    const out: number[] = [];
    const view = new DataView(bytes.buffer, bytes.byteOffset);
    for (let y = 0; y < s.height; y++) {
        for (let x = 0; x < s.width; x++) {
            const at = s.address + y * s.pitch + (x * s.bpp) / 8;
            out.push(s.bpp === 32 ? view.getUint32(at, true) : s.bpp === 16 ? view.getUint16(at, true) : bytes[at]);
        }
    }
    return out;
}
