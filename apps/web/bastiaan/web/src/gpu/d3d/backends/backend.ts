/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// What Direct3D needs from a graphics API: GPU copies of the surfaces, the batched passes of a DrawPrimitives2 call
// rendered into them, and readbacks of what they rendered. The batches describe their state with WebGPU's names, which
// the WebGPU backend uses as they are and the WebGL2 backend translates.

import type { Kind } from '../dp2.ts';
import type { Surface, Surfaces } from '../surfaces.ts';
import { WebGlBackend } from './webgl/backend.ts';
import { requestDevice, WebGpuBackend } from './webgpu/backend.ts';

// The bits of a color write mask, WebGPU's
export const ColorWrite = { RED: 0x1, GREEN: 0x2, BLUE: 0x4, ALPHA: 0x8, ALL: 0xf };

// The fixed function state of a draw, the key names it for caches
export interface PipelineState {
    key: string;
    kind: Kind;
    blend: GPUBlendState | undefined;
    cullMode: GPUCullMode;
    frontFace: GPUFrontFace;
    depthStencil: GPUDepthStencilState | undefined;
    writeMask: number;
}

export interface SamplerState {
    key: string;
    descriptor: GPUSamplerDescriptor;
}

export type ColorKey = '2d' | 'cube' | null;

export interface Draw {
    type: 'draw';
    version: number;
    streams: string;
    pipeline: PipelineState;
    // Flat shading, which takes the colors of a primitive's first vertex
    flat: boolean;
    colorKey: ColorKey;
    clipPlanes: number;
    // Wrapped primitives pull adjacent vertices from the indices before rasterizing
    wrap: boolean;
    // The word of the draw's uniforms in the batch
    uniform: number;
    textures: (Surface | null)[];
    samplers: SamplerState[];
    firstIndex: number;
    indexCount: number;
    viewport: [number, number, number, number, number, number];
    scissor: [number, number, number, number];
    stencilRef: number;
}

// Rectangles of the target, the Z buffer and its stencil set to values; the uniforms hold the color and the depth too
export interface Clear {
    type: 'clear';
    key: string;
    uniform: number;
    rects: [number, number, number, number][];
    color: [number, number, number, number];
    depth: number;
    stencil: number;
    writeMask: number;
    depthStencil: GPUDepthStencilState | undefined;
}

export interface Pass {
    target: Surface;
    zbuffer: Surface | null;
    items: (Draw | Clear)[];
}

// One DrawPrimitives2 call: its passes and the words of their uniforms, vertices and indices
export interface Batch {
    passes: Pass[];
    uniforms: Uint32Array;
    vertices: Uint32Array;
    indices: Uint32Array;
}

// Rows of BGRA pixels
export interface Pixels {
    data: Uint8Array;
    bytesPerRow: number;
}

// A region of a GPU surface copied without scaling, in guest row order.
export interface TextureCopy {
    src: [number, number];
    dst: [number, number];
    size: [number, number];
}

export interface Backend {
    // For the stats
    readonly name: string;
    // Whether DXT textures stay compressed on the GPU
    readonly compressed: boolean;
    draws: number;
    // Makes the GPU copy of a surface in surface.texture
    createTexture(surface: Surface): void;
    destroyTexture(surface: Surface): void;
    // Uploads a level of a face: compressed blocks, V8U8 pairs or BGRA pixels, as the surface's GPU format says
    write(surface: Surface, mip: number, face: number, data: Uint8Array, width: number, height: number): void;
    // Fills a render target with a color, RGBA from 0 to 1
    clear(surface: Surface, color: number[]): void;
    // Hands the pixels of a render target to `use`, right away or once the returned promise settles
    read(surface: Surface, use: (pixels: Pixels) => void): Promise<void> | null;
    copy(source: Surface, target: Surface, regions: TextureCopy[]): void;
    presenter(canvas: HTMLCanvasElement): ((surface: Surface) => void) | null;
    render(batch: Batch, surfaces: Surfaces): void;
    // Drops what the backend keeps for surfaces that are gone
    prune(alive: Set<Surface>): void;
}

// Firefox delivers WebGPU readbacks only on its device polls, which every Present would wait for, while WebGL2 reads
// back as soon as the GPU is done. Other browsers read back WebGPU faster, so WebGL2 is their fallback. Null without
// either.
export async function requestBackend(): Promise<Backend | null> {
    const firefox = globalThis.navigator?.userAgent.includes('Firefox/');
    if (firefox) {
        const gl = WebGlBackend.create();
        if (gl) return gl;
    }
    const device = await requestDevice();
    if (device) return new WebGpuBackend(device);
    return firefox ? null : WebGlBackend.create();
}
