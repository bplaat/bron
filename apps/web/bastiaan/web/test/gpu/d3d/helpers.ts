/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// What the Direct3D tests build like the driver does: command buffers, vertices, surface registrations and a machine

import { OP } from '../../../src/gpu/d3d/dp2.ts';
import type { D3dCpu } from '../../../src/gpu/d3d/surfaces.ts';
import { GPU_OP_D3D_SURFACE, GPU_SURFACE_VRAM } from '../../../src/gpu/protocol.ts';

// The values of d3dtypes.h that the tests set and the sources don't name
// D3DTEXTUREBLEND, DirectX 5's TEXTUREMAPBLEND
export const TBLEND = {
    DECAL: 1,
    MODULATE: 2,
    DECALALPHA: 3,
    MODULATEALPHA: 4,
    DECALMASK: 5,
    MODULATEMASK: 6,
    COPY: 7,
    ADD: 8,
};
// D3DTEXTUREFILTER, DirectX 5's TEXTUREMAG and TEXTUREMIN
export const FILTER = { NEAREST: 1, LINEAR: 2, MIPNEAREST: 3, MIPLINEAR: 4, LINEARMIPNEAREST: 5, LINEARMIPLINEAR: 6 };
// D3DTEXTUREADDRESS
export const ADDRESS = { WRAP: 1, MIRROR: 2, CLAMP: 3, BORDER: 4 };
// D3DBLEND
export const BLEND = {
    ZERO: 1,
    ONE: 2,
    SRCCOLOR: 3,
    INVSRCCOLOR: 4,
    SRCALPHA: 5,
    INVSRCALPHA: 6,
    DESTALPHA: 7,
    INVDESTALPHA: 8,
    DESTCOLOR: 9,
    INVDESTCOLOR: 10,
    SRCALPHASAT: 11,
    BOTHSRCALPHA: 12,
    BOTHINVSRCALPHA: 13,
};
// D3DCMPFUNC
export const CMPFUNC = {
    NEVER: 1,
    LESS: 2,
    EQUAL: 3,
    LESSEQUAL: 4,
    GREATER: 5,
    NOTEQUAL: 6,
    GREATEREQUAL: 7,
    ALWAYS: 8,
};
// The FVFs of DirectX 6's vertex types: D3DVERTEX (XYZ, NORMAL, TEX1), D3DLVERTEX (XYZ, RESERVED1, DIFFUSE,
// SPECULAR, TEX1) and D3DTLVERTEX (XYZRHW, DIFFUSE, SPECULAR, TEX1), each 32 bytes
export const FVF = { VERTEX: 0x112, LVERTEX: 0x1e2, TLVERTEX: 0x1c4 };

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
