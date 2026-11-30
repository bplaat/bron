/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 * SPDX-License-Identifier: MIT
 */

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createBackup, readBackup } from '../src/backup.ts';
import { decompress } from '../src/persist.ts';

function vmState() {
    const index = new TextEncoder().encode(JSON.stringify({ state: [1], buffer_infos: [{ offset: 0, length: 4 }] }));
    const bufferOffset = (16 + index.length + 3) & ~3;
    const data = new ArrayBuffer(bufferOffset + 4);
    const header = new DataView(data);
    header.setInt32(0, -2039052682, true);
    header.setUint32(4, 6, true);
    header.setUint32(8, data.byteLength, true);
    header.setUint32(12, index.length, true);
    new Uint8Array(data, 16, index.length).set(index);
    header.setUint32(bufferOffset, 12345, true);
    return data;
}

test('a VM backup preserves the native state and GPU maps and typed arrays', async () => {
    const state = vmState();
    const gpu = {
        palettes: new Map([['1:2', new Uint8Array([0, 15, 255]).subarray(1)]]),
        transforms: new Map([[1, new Float32Array([0.5, -0, NaN])]]),
        limit: Infinity,
    };
    const restored = await readBackup(await createBackup('build-a', state, gpu), 'build-a');
    assert.deepEqual((await decompress(restored.state)).buffer, state);
    assert.deepEqual(restored.gpu, gpu);
});

test('a VM backup rejects other disk builds, wrong file types, and a damaged compressed state', async () => {
    const file = await createBackup('build-a', vmState(), null);
    await assert.rejects(readBackup(file, 'build-b'), /different Windows XP disk build/);
    await assert.rejects(readBackup(new Blob(['unrelated']), 'build-a'), /Choose a Windows XP/);
    await assert.rejects(readBackup(file.slice(0, -5), 'build-a'));
});
