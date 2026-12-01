/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// What render.ts sets up in VRAM and render.spec.ts draws with: a render target of SIZE x SIZE with a Z buffer and a
// 2x2 texture, whose handles are their address plus one like surfaceCommand gives them
export const SIZE = 64;
export const PITCH = SIZE * 4;
export const [TARGET, ZBUFFER, TEXTURE] = [0x1, 0x10001, 0x30001];

// The window.d3d of render.html
export interface D3dPage {
    // The backend's name, null when the browser has none of this kind
    backend: string | null;
    // Draws a command buffer over vertices with a flexible vertex format, then reads the target back like a lock
    // does: its pixels as 0xRRGGBB, row by row
    draw(commands: number[], fvf: number, vertices: number[], count: number): Promise<number[]>;
}
