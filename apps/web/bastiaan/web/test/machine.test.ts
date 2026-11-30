/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The plain views patched over v86's memory and register proxies

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import type { V86 } from 'v86';
import { cpu, patchMemoryViews } from '../src/machine.ts';

describe('memory views', () => {
    function machine() {
        const memory = new WebAssembly.Memory({ initial: 1, maximum: 2 });
        const target = {
            wasm_memory: memory,
            mem8: new Uint8Array(0),
            reg32: new Int32Array(memory.buffer, 64, 8),
            cr: new Int32Array(memory.buffer, 580, 8),
        };
        const emulator = { v86: { cpu: target } } as unknown as V86;
        patchMemoryViews(emulator);
        return { memory, cpu: cpu(emulator) };
    }

    test('views share the bytes of the memory and stay the same array', () => {
        const { memory, cpu } = machine();
        cpu.reg32[3] = 0x1234;
        cpu.cr[0] = -1;
        assert.equal(new Int32Array(memory.buffer)[16 + 3], 0x1234);
        assert.equal(new Int32Array(memory.buffer)[145], -1);
        assert.equal(cpu.reg32, cpu.reg32);
    });

    test('memory set later and grown memory get new views', () => {
        const { memory, cpu } = machine();
        assert.equal(cpu.mem8.length, 0);
        cpu.mem8 = new Uint8Array(memory.buffer, 4096, 4096);
        cpu.mem8[0] = 42;
        const before = cpu.mem8;
        memory.grow(1);
        assert.notEqual(cpu.mem8, before);
        assert.equal(cpu.mem8.length, 4096);
        assert.equal(cpu.mem8[0], 42);
        assert.equal(cpu.reg32.length, 8);
    });
});
