/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The .winxp VM backup: what it keeps, and the files it refuses before anything is replaced

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { createBackup, readBackup } from '../src/backup.ts';
import { compress, decompress } from '../src/persist.ts';

// A v86 version 6 snapshot: its header, a JSON index and the buffers it points into
function vmState(bufferInfos = [{ offset: 0, length: 4 }]) {
    const index = new TextEncoder().encode(JSON.stringify({ state: [1], buffer_infos: bufferInfos }));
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

// A backup file put together by hand, to get past what createBackup checks
async function backupFile(manifest: string, state: ArrayBuffer) {
    const json = new TextEncoder().encode(manifest);
    const header = new Uint8Array(12);
    header.set(new TextEncoder().encode('WINXPBK1'));
    new DataView(header.buffer).setUint32(8, json.length, true);
    return new Blob([header, json, await compress(state)]);
}

describe('VM backups', () => {
    test('preserve the native state and the GPU maps and typed arrays', async () => {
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

    test('are only made of a v86 state', async () => {
        await assert.rejects(createBackup('build-a', new ArrayBuffer(64), null), /invalid v86 state/);
    });

    test('refuse other disk builds, other files and a damaged compressed state', async () => {
        const file = await createBackup('build-a', vmState(), null);
        await assert.rejects(readBackup(file, 'build-b'), /different Windows XP disk build/);
        await assert.rejects(readBackup(new Blob(['unrelated']), 'build-a'), /Choose a Windows XP/);
        await assert.rejects(readBackup(file.slice(0, 20), 'build-a'), /manifest is incomplete/);
        await assert.rejects(readBackup(file.slice(0, -5), 'build-a'));
    });

    test('refuse a state of another size than the manifest declares', async () => {
        const state = vmState();
        const manifest = (stateSize: number) => JSON.stringify({ build: 'build-a', stateSize, gpu: null });
        await assert.rejects(readBackup(await backupFile(manifest(8), state), 'build-a'), /invalid size/);
        await assert.rejects(
            readBackup(await backupFile(manifest(state.byteLength - 4), state), 'build-a'),
            /larger than declared/,
        );
        await assert.rejects(
            readBackup(await backupFile(manifest(state.byteLength + 4), state), 'build-a'),
            /incomplete/,
        );
    });

    test('refuse buffers outside the state and a manifest with a prototype', async () => {
        const outside = vmState([{ offset: 0, length: 64 }]);
        const manifest = JSON.stringify({ build: 'build-a', stateSize: outside.byteLength, gpu: null });
        await assert.rejects(readBackup(await backupFile(manifest, outside), 'build-a'), /invalid v86 buffer index/);
        const polluted = '{"build":"build-a","stateSize":16,"gpu":{"__proto__":{"admin":true}}}';
        await assert.rejects(readBackup(await backupFile(polluted, vmState()), 'build-a'), /manifest is invalid/);
    });
});
