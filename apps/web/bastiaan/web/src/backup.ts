/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 * SPDX-License-Identifier: MIT
 */

import { compress, decompress } from './persist.ts';

// A fixed header, a UTF-8 manifest, then the gzipped v86 snapshot including the disk's written blocks.
const MAGIC = new TextEncoder().encode('WINXPBK1');
const HEADER_SIZE = MAGIC.length + 4;
const MAX_MANIFEST_SIZE = 16 * 1024 * 1024;
const MAX_STATE_SIZE = 0x7fffffff; // v86's snapshot length is a signed 32-bit integer

const ARRAYS = { Uint8Array, Uint16Array, Uint32Array, Int32Array, Float32Array, Float64Array };

// IndexedDB keeps Maps and typed arrays by structured clone. Keep those same values in the portable manifest.
function encodeGraphics(_key: string, value: unknown) {
    if (value instanceof Map) return { type: 'Map', data: [...value.entries()] };
    if (ArrayBuffer.isView(value)) {
        return {
            type: value.constructor.name,
            data: Array.from(new Uint8Array(value.buffer, value.byteOffset, value.byteLength)),
        };
    }
    if (typeof value === 'number' && (!Number.isFinite(value) || Object.is(value, -0))) {
        return { type: 'Number', data: Object.is(value, -0) ? '-0' : String(value) };
    }
    return value;
}

function decodeGraphics(key: string, value: unknown) {
    if (key === '__proto__') throw new Error('The backup manifest is invalid.');
    if (!value || typeof value !== 'object' || !('type' in value) || !('data' in value)) return value;
    const { type, data } = value;
    if (type === 'Map' && Array.isArray(data)) return new Map(data);
    if (type === 'Number' && typeof data === 'string') return Number(data);
    if (typeof type === 'string' && Object.hasOwn(ARRAYS, type) && Array.isArray(data)) {
        const array = ARRAYS[type as keyof typeof ARRAYS];
        return new array(Uint8Array.from(data).buffer);
    }
    return value;
}

function checkVmState(state: ArrayBuffer) {
    if (state.byteLength >= 16 && state.byteLength <= MAX_STATE_SIZE) {
        const header = new DataView(state);
        // v86 version 6 snapshots have a 16-byte header and a JSON index followed by the buffers.
        const infoSize = header.getUint32(12, true);
        if (
            header.getInt32(0, true) === -2039052682 &&
            header.getUint32(4, true) === 6 &&
            header.getUint32(8, true) === state.byteLength &&
            infoSize > 0 &&
            infoSize <= state.byteLength - 16
        )
            return;
    }
    throw new Error('The backup contains an invalid v86 state.');
}

function checkStateBuffers(state: ArrayBuffer) {
    checkVmState(state);
    const indexSize = new DataView(state).getUint32(12, true);
    const index = JSON.parse(new TextDecoder().decode(new Uint8Array(state, 16, indexSize)));
    const capacity = state.byteLength - ((16 + indexSize + 3) & ~3);
    if (
        !Array.isArray(index?.state) ||
        !index.state.length ||
        !Array.isArray(index?.buffer_infos) ||
        index.buffer_infos.some(
            ({ offset, length }: { offset: number; length: number }) =>
                !Number.isInteger(offset) ||
                !Number.isInteger(length) ||
                offset < 0 ||
                length < 0 ||
                offset + length > capacity,
        )
    )
        throw new Error('The backup contains an invalid v86 buffer index.');
}

export async function createBackup(build: string, state: ArrayBuffer, gpu: unknown) {
    checkVmState(state);
    const manifest = new TextEncoder().encode(
        JSON.stringify({ build, stateSize: state.byteLength, gpu }, encodeGraphics),
    );
    if (manifest.byteLength > MAX_MANIFEST_SIZE) throw new Error('The graphics state is too large to export.');
    const header = new Uint8Array(HEADER_SIZE);
    header.set(MAGIC);
    new DataView(header.buffer).setUint32(MAGIC.length, manifest.byteLength, true);
    return new Blob([header, manifest, await compress(state)], { type: 'application/octet-stream' });
}

export async function readBackup(file: Blob, build: string) {
    const header = new Uint8Array(await file.slice(0, HEADER_SIZE).arrayBuffer());
    if (header.length !== HEADER_SIZE || !MAGIC.every((byte, i) => byte === header[i])) {
        throw new Error('Choose a Windows XP .winxp backup file.');
    }
    const manifestSize = new DataView(header.buffer).getUint32(MAGIC.length, true);
    const stateOffset = HEADER_SIZE + manifestSize;
    if (!manifestSize || manifestSize > MAX_MANIFEST_SIZE || stateOffset >= file.size) {
        throw new Error('The backup manifest is incomplete or damaged.');
    }
    const {
        build: savedBuild,
        stateSize,
        gpu,
    } = JSON.parse(await file.slice(HEADER_SIZE, stateOffset).text(), decodeGraphics);
    if (savedBuild !== build) throw new Error('This backup belongs to a different Windows XP disk build.');
    if (
        !Number.isInteger(stateSize) ||
        stateSize < 16 ||
        stateSize > MAX_STATE_SIZE ||
        file.size - stateOffset > stateSize + 1024 * 1024
    )
        throw new Error('The backup state has an invalid size.');
    const state = new Uint8Array(await file.slice(stateOffset).arrayBuffer());
    checkStateBuffers((await decompress(state, stateSize)).buffer);
    return { state, gpu };
}
