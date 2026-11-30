/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The protocol constants against the Rust side of the guest

import assert from 'node:assert/strict';
import fs from 'node:fs';
import { describe, test } from 'node:test';
import * as protocol from '../../src/gpu/protocol.ts';

describe('protocol', () => {
    test('the constants match guest/src/gpu.rs', () => {
        const rust = fs.readFileSync(new URL('../../../winxp-image/guest/src/gpu.rs', import.meta.url), 'utf8');
        const constants = [...rust.matchAll(/^pub const (\w+): (?:u32|usize) = ([0-9a-fx_]+);$/gim)];
        assert.deepEqual(constants.map(([, name]) => name).sort(), Object.keys(protocol).sort());
        for (const [, name, value] of constants) {
            const ts = (protocol as Record<string, number>)[name];
            assert.equal(ts >>> 0, Number(value.replaceAll('_', '')), name);
        }
    });
});
