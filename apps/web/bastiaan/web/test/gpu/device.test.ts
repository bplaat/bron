/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The command decoding of the graphics adapter and its scanline timeline

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import type { Rect, Surface } from '../../src/gpu/blit.ts';
import { GpuDevice, type GpuCpu } from '../../src/gpu/device.ts';
import * as protocol from '../../src/gpu/protocol.ts';
import { GUEST, pixels, rect, surface, VRAM } from './helpers.ts';

describe('device', () => {
    // A machine without paging, so linear addresses are physical
    function cpu(): GpuCpu & { dirty: number } {
        const state = {
            mem8: new Uint8Array(1 << 20),
            cr: new Int32Array(8),
            devices: { vga: { svga_memory: new Uint8Array(1 << 16), svga_height: 768 } },
            dirty: 0,
            svga_mark_dirty() {
                state.dirty++;
            },
        };
        return state;
    }

    const surfaceWords = (s: Surface) => [s.kind, s.address, s.pitch >>> 0, s.bpp, s.width, s.height];
    const rectWords = (r: Rect) => [r.left, r.top, r.right, r.bottom].map((v) => v >>> 0);

    test('decodes a blit like the driver encodes it', () => {
        const machine = cpu();
        const dst = surface(VRAM, 0, 4, 2, 32);
        const src = surface(GUEST, 0x2000, 4, 2, 8);
        machine.mem8.set([0, 1, 2, 3, 3, 2, 1, 0], 0x2000);
        const xlate = [0x10, 0x20, 0x30, 0x40];
        const words = [
            protocol.GPU_OP_BLT,
            protocol.GPU_BLT_SOURCE,
            protocol.ROP_SRCCOPY,
            ...surfaceWords(dst),
            ...surfaceWords(src),
            ...rectWords(rect(0, 0, 4, 2)),
            ...rectWords(rect(0, 0, 4, 2)),
            0,
            0,
            0,
            0,
            0,
            xlate.length,
            1,
            ...xlate,
            ...rectWords(rect(0, 0, 4, 2)),
        ];
        const at = 0x1000;
        new Uint32Array(machine.mem8.buffer, at, words.length).set(words);
        const device = new GpuDevice(machine);
        assert.equal(device.execute(at, words.length * 4), protocol.V86_GPU_DONE);
        assert.deepEqual(
            pixels(machine.devices.vga.svga_memory, dst),
            [0x10, 0x20, 0x30, 0x40, 0x40, 0x30, 0x20, 0x10],
        );
        assert.equal(machine.dirty, 1);

        // A source the page tables don't reach is declined
        words[3 + 6 + 1] = 0x200000;
        new Uint32Array(machine.mem8.buffer, at, words.length).set(words);
        assert.equal(device.execute(at, words.length * 4), protocol.V86_GPU_PUNT);
        assert.equal(device.execute(at, 6), protocol.V86_GPU_INVALID);
    });

    test('keeps a 60 Hz timeline with the blank after the visible lines', () => {
        const device = new GpuDevice(cpu());
        const frame = 1000 / 60;
        assert.equal(device.scanline(0), 0);
        const middle = device.scanline(frame / 2);
        assert.ok(middle > 300 && middle < 768);
        assert.ok(device.scanline(frame * 0.99) & protocol.V86_GPU_VBLANK);
        assert.equal(device.scanline(frame * 2.5) >>> 16, 2);
    });
});
