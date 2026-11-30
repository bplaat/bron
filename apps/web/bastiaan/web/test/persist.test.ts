/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// What a saved session or a VM backup is made of without IndexedDB: the compression and the v86 state

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import type { V86 } from 'v86';
import type { AsyncDisk } from '../src/machine.ts';
import { compress, decompress, saveVmState } from '../src/persist.ts';

describe('compression', () => {
    test('data survives a round trip', async () => {
        const data = Uint8Array.from({ length: 4096 }, (_, i) => i * 7);
        assert.deepEqual(await decompress(await compress(data)), data);
    });

    test('an expected size refuses more or less data', async () => {
        const packed = await compress(new Uint8Array(100));
        assert.equal((await decompress(packed, 100)).length, 100);
        await assert.rejects(decompress(packed, 99), /larger than declared/);
        await assert.rejects(decompress(packed, 101), /incomplete/);
    });
});

describe('machine state', () => {
    // An emulator whose save_state records what the disk and the network card hold at that moment
    function machine() {
        const pageMac = new Uint8Array([2, 0, 0, 0, 0, 1]);
        const guestMac = new Uint8Array([0x52, 0x54, 0, 0x12, 0x34, 0x56]);
        const net = { mac: pageMac, mac_address_in_state: guestMac };
        const diskState = [[1, 2, 3]];
        const disk = { get_state: () => diskState } as unknown as AsyncDisk;
        const seen: { disk: unknown; mac: Uint8Array }[] = [];
        const emulator = {
            v86: { cpu: { devices: { net } } },
            async save_state() {
                seen.push({ disk: disk.get_state(), mac: net.mac });
                return new ArrayBuffer(16);
            },
        } as unknown as V86;
        return { emulator, disk, diskState, net, pageMac, guestMac, seen };
    }

    test('keeps the guest MAC and leaves the disk out unless asked', async () => {
        const { emulator, disk, diskState, net, pageMac, guestMac, seen } = machine();
        await saveVmState(emulator, disk, false);
        await saveVmState(emulator, disk, true);
        assert.deepEqual(seen, [
            { disk: [[]], mac: guestMac },
            { disk: diskState, mac: guestMac },
        ]);
        // The page goes on with its own MAC and the real disk state
        assert.equal(net.mac, pageMac);
        assert.equal(disk.get_state(), diskState);
    });

    test('puts the MAC and the disk back when saving fails', async () => {
        const { emulator, disk, diskState, net, pageMac } = machine();
        (emulator as unknown as { save_state: () => Promise<never> }).save_state = () =>
            Promise.reject(new Error('out of memory'));
        await assert.rejects(saveVmState(emulator, disk, false), /out of memory/);
        assert.equal(net.mac, pageMac);
        assert.equal(disk.get_state(), diskState);
    });
});
