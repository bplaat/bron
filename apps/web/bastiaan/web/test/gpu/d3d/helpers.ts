/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// What the Direct3D tests build like the driver does: command buffers, vertices, surface registrations and a machine

import { OP } from '../../../src/gpu/d3d/dp2.ts';
import type { D3dCpu } from '../../../src/gpu/d3d/surfaces.ts';
import { GPU_OP_D3D_SURFACE, GPU_SURFACE_VRAM } from '../../../src/gpu/protocol.ts';

// A DrawPrimitives2 command buffer or vertices, little endian
export class Commands {
    bytes: number[] = [];

    u8(value: number) {
        this.bytes.push(value & 255);
        return this;
    }

    u16(value: number) {
        return this.u8(value).u8(value >> 8);
    }

    u32(value: number) {
        return this.u16(value).u16(value >>> 16);
    }

    f32(...values: number[]) {
        for (const value of values) this.bytes.push(...new Uint8Array(new Float32Array([value]).buffer));
        return this;
    }

    op(op: number, count: number) {
        return this.u8(op).u8(0).u16(count);
    }

    states(...pairs: number[]) {
        this.op(OP.RENDERSTATE, pairs.length / 2);
        for (const value of pairs) this.u32(value);
        return this;
    }

    // Clears the target and the Z buffer of a width x height viewport
    clear(color: number, width: number, height: number) {
        return this.op(OP.CLEAR, 1)
            .u32(1 | 2)
            .u32(color)
            .f32(1)
            .u32(0)
            .u32(0)
            .u32(0)
            .u32(width)
            .u32(height);
    }

    get data() {
        return new Uint8Array(this.bytes);
    }
}

// A machine without paging, so linear addresses are physical
export const d3dCpu = (vramSize = 1 << 20, memSize = 4096): D3dCpu => ({
    mem8: new Uint8Array(memSize),
    cr: new Int32Array(8),
    devices: { vga: { svga_memory: new Uint8Array(vramSize) } },
    svga_mark_dirty() {},
});

export interface SurfaceLevel {
    address: number;
    pitch: number;
    width: number;
    height: number;
}

// GPU_OP_D3D_SURFACE of a VRAM surface: the first level, then the others. Handles and surface locals follow the
// addresses, so surfaces don't replace each other.
export function surfaceCommand(flags: number, format: number, first: SurfaceLevel, more: SurfaceLevel[] = []) {
    const id = (level: SurfaceLevel) => level.address + 1;
    const { address, pitch, width, height } = first;
    return new Uint32Array([
        GPU_OP_D3D_SURFACE,
        1,
        id(first),
        id(first),
        flags,
        format,
        width,
        height,
        GPU_SURFACE_VRAM,
        address,
        pitch,
        0,
        more.length,
        ...more.flatMap((level) => [id(level), id(level), level.address, level.pitch, level.width, level.height]),
    ]);
}
