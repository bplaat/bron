/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Keeps the session across reloads in IndexedDB: the machine state (RAM, CPU and devices) plus the disk blocks Windows
// wrote, grouped per disk chunk. Both are saved together in one transaction while the emulator is paused, so they
// always match: a disk without the RAM that cached it would corrupt FAT32. Saves belong to one build of the disk.
// Best-effort storage on purpose: navigator.storage.persist() shows a permission prompt in Firefox.

import type { V86 } from 'v86';
import { cpu, type AsyncDisk } from './machine.ts';

const BLOCK_SIZE = 256; // v86's block size for chunked disks
const STORES = ['state', 'chunks'];
const DISK_GENERATION = 'disk-generation';

export interface Chunk {
    index: number;
    mask: Uint8Array<ArrayBuffer>;
    data: Uint8Array<ArrayBuffer>;
}

export interface Session {
    state: ArrayBuffer;
    chunks: Chunk[];
    // What the page knows of the guest's Direct3D, which the machine state doesn't hold
    gpu: unknown;
}

const request = <T>(req: IDBRequest<T>) =>
    new Promise<T>((resolve, reject) => {
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => reject(req.error);
    });

const committed = (tx: IDBTransaction) =>
    new Promise<void>((resolve, reject) => {
        tx.oncomplete = () => resolve();
        tx.onabort = () => reject(tx.error);
    });

async function transform(
    data: ArrayBuffer | Uint8Array<ArrayBuffer>,
    Stream: typeof CompressionStream | typeof DecompressionStream,
    expectedSize?: number,
) {
    let stream = new Blob([data]).stream().pipeThrough(new Stream('gzip'));
    if (expectedSize !== undefined) {
        let remaining = expectedSize;
        stream = stream.pipeThrough(
            new TransformStream<Uint8Array<ArrayBuffer>, Uint8Array<ArrayBuffer>>({
                transform(chunk, controller) {
                    remaining -= chunk.byteLength;
                    if (remaining < 0) throw new Error('The backup state is larger than declared.');
                    controller.enqueue(chunk);
                },
                flush() {
                    if (remaining !== 0) throw new Error('The backup state is incomplete.');
                },
            }),
        );
    }
    return new Uint8Array(await new Response(stream).arrayBuffer());
}
export const compress = (data: ArrayBuffer | Uint8Array<ArrayBuffer>) => transform(data, CompressionStream);
export const decompress = (data: Uint8Array<ArrayBuffer>, expectedSize?: number) =>
    transform(data, DecompressionStream, expectedSize);

// Keep the guest's MAC in snapshots, even when v86 translates it to a different address for this page.
export async function saveVmState(emulator: V86, disk: AsyncDisk, includeDisk: boolean) {
    const net = cpu(emulator).devices.net;
    const mac = net?.mac;
    const diskState = disk.get_state;
    if (!includeDisk) disk.get_state = () => [[]];
    if (net?.mac_address_in_state) net.mac = net.mac_address_in_state;
    try {
        return await emulator.save_state();
    } finally {
        disk.get_state = diskState;
        if (net && mac) net.mac = mac;
    }
}

export class SessionStore {
    db: IDBDatabase;
    outdated: boolean;
    saving = false;
    disk!: AsyncDisk;
    blocksPerChunk = 0;
    dirty = new Set<number>();
    private generation: number | undefined;
    private invalidated = false;

    static async open(build: string) {
        const name = `winxp-${build}`;
        // Saves of older builds no longer fit the disk, outdated tells the page one was dropped
        const older = ((await indexedDB.databases?.()) ?? [])
            .map((database) => database.name)
            .filter((other): other is string => !!other?.startsWith('winxp-') && other !== name);
        older.forEach((other) => indexedDB.deleteDatabase(other));
        const open = indexedDB.open(name, 1);
        open.onupgradeneeded = () => STORES.forEach((store) => open.result.createObjectStore(store));
        return new SessionStore(await request(open), older.length > 0);
    }

    constructor(db: IDBDatabase, outdated: boolean) {
        this.db = db;
        this.outdated = outdated;
    }

    // Resolves to the saved session or null without a save
    async load(): Promise<Session | null> {
        const tx = this.db.transaction(STORES, 'readonly');
        const store = tx.objectStore('state');
        const [state, gpu, chunks, generation] = await Promise.all([
            request<Uint8Array<ArrayBuffer> | undefined>(store.get('state')),
            request<unknown>(store.get('gpu')),
            request<Chunk[]>(tx.objectStore('chunks').getAll()),
            request<number | undefined>(store.get(DISK_GENERATION)),
        ]);
        this.generation = generation;
        if (!state) return null;
        return {
            state: (await decompress(state)).buffer,
            gpu,
            chunks: await Promise.all(chunks.map(async (chunk) => ({ ...chunk, data: await decompress(chunk.data) }))),
        };
    }

    async replace(backup?: { state: Uint8Array<ArrayBuffer>; gpu: unknown }) {
        const tx = this.db.transaction(STORES, 'readwrite');
        const state = tx.objectStore('state');
        const generation = state.get(DISK_GENERATION) as IDBRequest<number | undefined>;
        generation.onsuccess = () => {
            STORES.forEach((store) => tx.objectStore(store).clear());
            state.put((generation.result ?? 0) + 1, DISK_GENERATION);
            if (backup) {
                state.put(backup.state, 'state');
                state.put(backup.gpu, 'gpu');
            }
        };
        await committed(tx);
    }

    clear() {
        return this.replace();
    }

    // Disk chunks with blocks written since the last save
    track(disk: AsyncDisk, chunkSize: number) {
        this.disk = disk;
        this.blocksPerChunk = chunkSize / BLOCK_SIZE;
        // Everything written so far, also by the snapshot, is not saved yet
        for (const block of disk.block_cache_is_write) this.dirty.add(Math.floor(block / this.blocksPerChunk));
        const write = disk.set.bind(disk);
        disk.set = (offset, data, done) => {
            const first = Math.floor(offset / BLOCK_SIZE / this.blocksPerChunk);
            const last = Math.floor((offset + data.length - 1) / BLOCK_SIZE / this.blocksPerChunk);
            for (let chunk = first; chunk <= last; chunk++) this.dirty.add(chunk);
            write(offset, data, done);
        };
    }

    // Puts saved disk blocks back, before the emulator runs
    restore(disk: AsyncDisk, chunks: Chunk[]) {
        for (const { index, mask, data } of chunks) {
            for (let i = 0; i < mask.length * 8; i++) {
                if (!(mask[i >> 3] & (1 << (i & 7)))) continue;
                const block = index * (data.length / BLOCK_SIZE) + i;
                disk.block_cache.set(block, data.slice(i * BLOCK_SIZE, (i + 1) * BLOCK_SIZE));
                disk.block_cache_is_write.add(block);
            }
        }
    }

    // Copies a chunk's written blocks into one buffer with a bitmask of which are set
    readChunk(index: number): Chunk {
        const data = new Uint8Array(this.blocksPerChunk * BLOCK_SIZE);
        const mask = new Uint8Array(this.blocksPerChunk / 8);
        for (let i = 0; i < this.blocksPerChunk; i++) {
            const block = index * this.blocksPerChunk + i;
            if (!this.disk.block_cache_is_write.has(block)) continue;
            data.set(this.disk.block_cache.get(block)!, i * BLOCK_SIZE);
            mask[i >> 3] |= 1 << (i & 7);
        }
        return { index, mask, data };
    }

    // `gpu` gives what the page keeps of the guest's Direct3D, taken while the machine stands still before its state:
    // what only the GPU rendered goes into the VRAM first
    async save(emulator: V86, gpu: () => Promise<unknown>) {
        if (this.saving || this.invalidated) return;
        this.saving = true;
        const running = emulator.is_running();
        try {
            // Capture state and changed chunks at the same instant, storing disk writes separately.
            let state: ArrayBuffer;
            let tables: unknown;
            let dirty: number[];
            let chunks: Chunk[];
            if (running) await emulator.stop();
            try {
                tables = await gpu();
                state = await saveVmState(emulator, this.disk, false);
                dirty = [...this.dirty];
                this.dirty.clear();
                chunks = dirty.map((index) => this.readChunk(index));
            } finally {
                if (running) emulator.run();
            }

            const packed = await compress(state);
            const packedChunks = await Promise.all(
                chunks.map(async (chunk) => ({ ...chunk, data: await compress(chunk.data) })),
            );
            const tx = this.db.transaction(STORES, 'readwrite');
            const store = tx.objectStore('state');
            const generation = store.get(DISK_GENERATION);
            generation.onsuccess = () => {
                // A tab that still has the old disk open must not put it back after a reset.
                if (generation.result !== this.generation) {
                    this.invalidated = true;
                    return;
                }
                store.put(packed, 'state');
                store.put(tables, 'gpu');
                for (const chunk of packedChunks) tx.objectStore('chunks').put(chunk, chunk.index);
            };
            await committed(tx).catch((error) => {
                dirty.forEach((index) => this.dirty.add(index)); // try again next time
                throw error;
            });
        } finally {
            this.saving = false;
        }
    }
}
