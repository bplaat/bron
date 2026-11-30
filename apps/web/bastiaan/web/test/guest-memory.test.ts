/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Linear addresses through the 32-bit and PAE page tables of the guest

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { readLinear, translate } from '../src/guest-memory.ts';

describe('guest memory', () => {
    test('walks 32-bit and PAE page tables', () => {
        const mem8 = new Uint8Array(1 << 22);
        const view = new DataView(mem8.buffer);
        const cr = new Int32Array(8);
        // 32-bit: directory at 0x1000, table at 0x2000, linear 0x00403000 to physical 0x5000
        cr[0] = 0x80000001;
        cr[3] = 0x1000;
        view.setUint32(0x1000 + 1 * 4, 0x2000 | 1, true);
        view.setUint32(0x2000 + 3 * 4, 0x5000 | 1, true);
        mem8.set([1, 2, 3], 0x5ffe);
        assert.equal(translate({ mem8, cr }, 0x00403123), 0x5123);
        assert.equal(translate({ mem8, cr }, 0x00404000), -1);
        // Reads stop at pages that are not present
        assert.equal(readLinear({ mem8, cr }, 0x00403ffe, 4), null);

        // PAE: pointer table at 0x8000, directory at 0x9000, a 2 MiB page
        cr[4] = 0x20;
        cr[3] = 0x8000;
        view.setUint32(0x8000, 0x9000 | 1, true);
        view.setUint32(0x9000 + 2 * 8, 0x200000 | 0x81, true);
        assert.equal(translate({ mem8, cr }, 0x00412345), 0x212345);
    });
});
