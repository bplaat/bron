/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Captures of the display driver's Direct3D commands with the guest memory they read: the conformance test records
// them in XP (winxp-image/gpu-test.mjs), the unit tests replay them through a D3dHost without the guest.

import type { Backend } from './backends/backend.ts';
import { D3dHost } from './host.ts';

// What a command read: its bytes, or null when the guest memory was not there
export interface Read {
    address: number;
    length: number;
    vram: boolean;
    data: string | null;
}

export interface Command {
    words: number[];
    reads: Read[];
}

export interface Capture {
    name: string;
    vram: number;
    // The surfaces and contexts when the recording started, like a saved session keeps them
    start: ReturnType<D3dHost['snapshot']>;
    commands: Command[];
}

const toBase64 = (data: Uint8Array) => {
    let text = '';
    for (let i = 0; i < data.length; i += 0x8000) text += String.fromCharCode(...data.subarray(i, i + 0x8000));
    return btoa(text);
};
const fromBase64 = (text: string) => Uint8Array.from(atob(text), (char) => char.charCodeAt(0));

// Captures as JSON, which keeps the maps and typed arrays of the start
const TYPED = { Uint8Array, Int32Array, Uint32Array, Float32Array, Float64Array } as const;
export const toJson = (capture: Capture) =>
    JSON.stringify(capture, (_, value: unknown) => {
        if (value instanceof Map) return { $map: [...value] };
        const typed = Object.entries(TYPED).find(([, Type]) => value instanceof Type);
        return typed ? { $typed: typed[0], values: Array.from(value as ArrayLike<number>) } : value;
    });
export const fromJson = (text: string): Capture =>
    JSON.parse(text, (_, value: { $map?: [unknown, unknown][]; $typed?: keyof typeof TYPED; values?: number[] }) => {
        if (value?.$map) return new Map(value.$map);
        if (value?.$typed) return TYPED[value.$typed].from(value.values!);
        return value;
    });

// Records what the host executes until stop() gives the capture
export function record(host: D3dHost, name: string) {
    const capture: Capture = {
        name,
        vram: host.surfaces.cpu.devices.vga.svga_memory.length,
        start: host.snapshot(),
        commands: [],
    };
    const [memory, execute] = [host.surfaces.memory, host.execute];
    let current: Command | null = null;
    host.surfaces.memory = (address, length, vram) => {
        const data = memory(address, length, vram);
        current?.reads.push({ address, length, vram, data: data && toBase64(data) });
        return data;
    };
    host.execute = (words, write) => {
        current = { words: Array.from(words), reads: [] };
        capture.commands.push(current);
        try {
            return execute.call(host, words, write);
        } finally {
            current = null;
        }
    };
    return () => {
        host.surfaces.memory = memory;
        host.execute = execute;
        return capture;
    };
}

// Executes a capture on a host of its own with `backend`, each command reading what it read when it was recorded
export function replay(capture: Capture, backend: Backend) {
    const host = new D3dHost({
        mem8: new Uint8Array(0),
        cr: new Int32Array(8),
        devices: { vga: { svga_memory: new Uint8Array(capture.vram) } },
        svga_mark_dirty() {},
    });
    host.enable(backend);
    host.restore(structuredClone(capture.start));
    let reads: Read[] = [];
    const memory = host.surfaces.memory;
    host.surfaces.memory = (address, length, vram) => {
        const at = reads.findIndex((read) => read.address === address && read.length === length && read.vram === vram);
        if (at >= 0) {
            const [read] = reads.splice(at, 1);
            return read.data === null ? null : fromBase64(read.data);
        }
        // A command's memory does not change while it runs: a recorded read around the range holds it too
        const around = reads.find(
            (read) =>
                read.vram === vram &&
                read.data !== null &&
                read.address <= address &&
                address + length <= read.address + read.length,
        );
        if (around) {
            const offset = address - around.address;
            return fromBase64(around.data!).subarray(offset, offset + length);
        }
        // Surfaces from before the recording upload from the replay's VRAM, which its readbacks fill
        if (vram) return memory(address, length, vram);
        throw new Error(`${capture.name}: a read of ${length} bytes at ${address} that was not recorded`);
    };
    for (const command of capture.commands) {
        reads = [...command.reads];
        host.execute(Uint32Array.from(command.words), () => true);
    }
    return host;
}
