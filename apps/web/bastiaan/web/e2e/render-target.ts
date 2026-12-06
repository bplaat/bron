/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// What render.ts sets up in VRAM and render.spec.ts draws with: render targets of SIZE x SIZE in XRGB8888 and RGB565
// with a Z buffer and a 2x2 texture, whose handles are their address plus one like surfaceCommand gives them
export const SIZE = 64;
export const PITCH = SIZE * 4;
export const [TARGET, ZBUFFER, TARGET16, TEXTURE] = [0x1, 0x10001, 0x20001, 0x30001];

// The window.d3d of render.html
export interface D3dPage {
    // The backend's name, null when the browser has none of this kind
    backend: string | null;
    // Registers a texture of a GPU_FORMAT_* with its pixel bytes rows tightly packed, with a source color key when
    // given: its handle
    texture(format: number, width: number, height: number, bytes: number[], colorKey?: number): number;
    // Registers six 1x1 cube faces in Direct3D face order
    cubeTexture(colors: number[]): number;
    // Draws a command buffer over vertices with a flexible vertex format, then reads the render target `target` back
    // like a lock does: its pixels as 0xRRGGBB, row by row
    draw(commands: number[], fvf: number, vertices: number[], count: number, target?: number): Promise<number[]>;
    // Replays a capture of the conformance test (src/gpu/d3d/capture.ts) as JSON, then reads its last context's
    // render target back: its width and pixels as 0xRRGGBB, row by row
    replay(json: string): Promise<{ width: number; pixels: number[] }>;
}
