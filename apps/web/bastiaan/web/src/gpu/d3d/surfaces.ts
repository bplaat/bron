/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The surfaces Direct3D uses, by DirectDraw local and handle, with their GPU copies. The VRAM (or guest memory) and
// the GPU each know which of them wrote last: the GPU copy is uploaded again before the GPU uses a surface the CPU
// wrote, and read back into the VRAM before the CPU reads one the GPU rendered, behind a fence the driver waits on.

import { readLinear, type GuestCpu } from '../../guest-memory.ts';
import {
    D3D_LEVEL_WORDS,
    D3D_MAX_LEVELS,
    D3D_SURFACE_HEADER_WORDS,
    GPU_D3D_COLOR_KEY,
    GPU_D3D_CUBE,
    GPU_D3D_RENDER_TARGET,
    GPU_D3D_TEXTURE,
    GPU_D3D_Z_BUFFER,
    GPU_FORMAT_BUFFER,
    GPU_FORMAT_DXT1,
    GPU_FORMAT_DXT3,
    GPU_FORMAT_V8U8,
    GPU_SURFACE_VRAM,
} from '../protocol.ts';
import type { Backend, Pixels } from './backends/backend.ts';
import {
    bytesPerPixel,
    decode,
    decodePixel,
    decodeV8U8,
    depthFormat,
    encode,
    isDepth,
    isDxt,
    knownFormat,
    spanBytes,
} from './formats.ts';

export interface Level {
    handle: number;
    slocal: number;
    address: number;
    pitch: number;
    width: number;
    height: number;
}

export interface D3dCpu extends GuestCpu {
    devices: { vga: { svga_memory: Uint8Array } };
    svga_mark_dirty(): void;
}

// A rectangle of memory: rows of bytes a pitch apart. The heap's surfaces share rows with their neighbors.
export interface Area {
    address: number;
    rowBytes: number;
    rows: number;
    pitch: number;
}

export function overlaps(a: Area, b: Area) {
    const end = (area: Area) => area.address + (area.rows - 1) * area.pitch + area.rowBytes;
    if (end(a) <= b.address || end(b) <= a.address) return false;
    // The rows of the shorter against the rows of the other they can meet
    const [short, tall] = a.rows <= b.rows ? [a, b] : [b, a];
    for (let row = 0; row < short.rows; row++) {
        const start = short.address + row * short.pitch;
        const stop = start + short.rowBytes;
        const pitch = tall.pitch || 1;
        const first = Math.max(0, Math.floor((start - tall.address) / pitch));
        const last = Math.min(tall.rows - 1, Math.floor((stop - 1 - tall.address) / pitch));
        for (let other = first; other <= last; other++) {
            const from = tall.address + other * tall.pitch;
            if (from < stop && start < from + tall.rowBytes) return true;
        }
    }
    return false;
}

let nextId = 1;

// The largest texture side and buffer, beyond the 2048 and the VRAM the driver offers
const MAX_DIMENSION = 4096;
const MAX_BUFFER = 1 << 26;

export class Surface {
    id = nextId++;
    local: number;
    flags: number;
    format: number;
    kind: number;
    colorKey: number | null;
    levels: Level[];
    palette = 0;
    // Whether the palette's entries carry alpha in their flags, DDRAWIPAL_ALPHA
    paletteAlpha = false;
    // The backend's GPU copy
    texture: object | null = null;
    keyedCopy: Surface | null = null;
    // Which side wrote last: the CPU's writes still have to reach the GPU copy, or the GPU's the memory
    private cpuDirty = true;
    gpuNewer = false;
    gpuRevision = 0;
    readback: { fence: number; write: boolean } | null = null;
    // Counts the CPU's writes, a readback doesn't overwrite what the CPU wrote after it started
    writes = 0;
    // The memory of each level, DXT blocks and buffers linear
    areas: Area[];

    get cpuNewer() {
        return this.cpuDirty;
    }

    set cpuNewer(dirty: boolean) {
        this.cpuDirty = dirty;
        if (dirty && this.keyedCopy) this.keyedCopy.cpuNewer = true;
    }

    constructor(local: number, flags: number, format: number, kind: number, colorKey: number | null, levels: Level[]) {
        this.local = local;
        this.flags = flags;
        this.format = format;
        this.kind = kind;
        this.colorKey = colorKey;
        this.levels = levels;
        const linear = isDxt(format) || format === GPU_FORMAT_BUFFER;
        this.areas = levels.map((level) => {
            const size = spanBytes(format, level.width, level.height, level.pitch);
            return linear
                ? { address: level.address, rowBytes: size, rows: 1, pitch: size }
                : {
                      address: level.address,
                      rowBytes: level.width * bytesPerPixel(format),
                      rows: level.height,
                      pitch: level.pitch,
                  };
        });
    }

    get width() {
        return this.levels[0].width;
    }

    get height() {
        return this.levels[0].height;
    }

    get vram() {
        return this.kind === GPU_SURFACE_VRAM;
    }

    // The mip levels of the GPU copy, only textures have more than one
    get mipLevels() {
        return this.flags & GPU_D3D_TEXTURE ? this.mips : 1;
    }

    gpuFormat(compressed: boolean): GPUTextureFormat {
        if (isDepth(this.format)) return depthFormat(this.format);
        if (this.format === GPU_FORMAT_V8U8) return 'rg8snorm';
        if (compressed && this.compressible()) {
            if (this.format === GPU_FORMAT_DXT1) return 'bc1-rgba-unorm';
            return this.format <= GPU_FORMAT_DXT3 ? 'bc2-rgba-unorm' : 'bc3-rgba-unorm';
        }
        return 'bgra8unorm';
    }

    // Cube maps have six faces of the same mip levels
    get faces() {
        return this.flags & GPU_D3D_CUBE ? 6 : 1;
    }

    get mips() {
        return Math.max(1, Math.floor(this.levels.length / this.faces));
    }

    // BC textures need a base size of whole blocks
    compressible() {
        return isDxt(this.format) && this.width % 4 === 0 && this.height % 4 === 0;
    }
}

export class Surfaces {
    cpu: D3dCpu;
    backend: Backend | null = null;
    private byHandle = new Map<string, { surface: Surface; level: number }>();
    private bySlocal = new Map<number, Surface>();
    all = new Set<Surface>();
    display: Surface | null = null;
    private scanout: Surface | null = null;
    palettes = new Map<string, Uint8Array>();
    private fence = 0;
    // The readbacks under way by fence
    private pending = new Map<number, Promise<void>>();
    // Called when a readback starts, the page can help the browser deliver it
    onReadback: (() => void) | null = null;
    uploads = 0;
    readbacks = 0;

    constructor(cpu: D3dCpu) {
        this.cpu = cpu;
    }

    // GPU_OP_D3D_SURFACE: the header, then the levels after the first. False for malformed words.
    register(words: Uint32Array) {
        if (words.length < D3D_SURFACE_HEADER_WORDS) return false;
        const [, local, handle, slocal, flags, format, width, height, kind, address, pitch, key, more] = words;
        if (
            !knownFormat(format) ||
            more >= D3D_MAX_LEVELS ||
            words.length < D3D_SURFACE_HEADER_WORDS + more * D3D_LEVEL_WORDS
        )
            return false;
        const levels: Level[] = [{ handle, slocal, address, pitch: pitch | 0, width, height }];
        for (let i = 0; i < more; i++) {
            const at = D3D_SURFACE_HEADER_WORDS + i * D3D_LEVEL_WORDS;
            const [h, s, a, p, w, ht] = words.subarray(at, at + D3D_LEVEL_WORDS);
            levels.push({ handle: h, slocal: s, address: a, pitch: p | 0, width: w, height: ht });
        }
        // Sizes Direct3D can have, in the VRAM when they live there, so decoding never allocates absurd amounts
        const vram = this.cpu.devices.vga.svga_memory.length;
        const fits = (level: Level) =>
            format === GPU_FORMAT_BUFFER
                ? level.width <= MAX_BUFFER
                : level.width <= MAX_DIMENSION && level.height <= MAX_DIMENSION;
        const inVram = (level: Level) =>
            kind !== GPU_SURFACE_VRAM ||
            level.address + spanBytes(format, level.width, level.height, level.pitch) <= vram;
        if (!levels.every((level) => fits(level) && inVram(level))) return false;
        // A DirectDraw surface keeps its palette when it comes again, also under another handle: texture loads
        // swap the handles of two surfaces
        const previous = this.bySlocal.get(slocal);
        const [palette, paletteAlpha] = [previous?.palette ?? 0, previous?.paletteAlpha ?? false];
        for (const level of levels) this.destroy(local, level.handle, level.slocal);
        const surface = new Surface(local, flags, format, kind, flags & GPU_D3D_COLOR_KEY ? key : null, levels);
        Object.assign(surface, { palette, paletteAlpha });
        levels.forEach((level, i) => {
            this.byHandle.set(`${local}:${level.handle}`, { surface, level: i });
            if (level.slocal) this.bySlocal.set(level.slocal, surface);
        });
        this.all.add(surface);
        return true;
    }

    private forget(surface: Surface) {
        for (const level of surface.levels) {
            if (this.byHandle.get(`${surface.local}:${level.handle}`)?.surface === surface)
                this.byHandle.delete(`${surface.local}:${level.handle}`);
            if (this.bySlocal.get(level.slocal) === surface) this.bySlocal.delete(level.slocal);
        }
        this.release(surface);
    }

    private release(surface: Surface) {
        if (surface === this.display) this.display = null;
        if (surface === this.scanout) this.scanout = null;
        if (surface.texture) this.backend?.destroyTexture(surface);
        surface.texture = null;
        this.dropKeyedCopy(surface);
        this.all.delete(surface);
    }

    // A windowed present needs a GPU copy of the desktop even when Direct3D has no primary handle.
    displayTarget(format: number, level: Level) {
        const { address, width, height, pitch } = level;
        const rowBytes = width * bytesPerPixel(format);
        const area = { address, rowBytes, rows: height, pitch };
        if (rowBytes > pitch || address + (height - 1) * pitch + rowBytes > this.cpu.devices.vga.svga_memory.length)
            return null;
        const matches = [...this.overlapping(area)];
        if (matches.length) {
            const [surface] = matches;
            return matches.length === 1 &&
                surface.format === format &&
                surface.flags & GPU_D3D_RENDER_TARGET &&
                !(surface.flags & GPU_D3D_CUBE) &&
                surface.levels[0].address === address &&
                surface.levels[0].pitch === pitch &&
                surface.width === width &&
                surface.height === height
                ? surface
                : null;
        }
        // Keep only the current screen copy. An old dirty copy awaits the next CPU access.
        if (this.scanout?.gpuNewer || this.scanout?.readback) return null;
        if (this.scanout) this.release(this.scanout);
        const surface = new Surface(0, GPU_D3D_RENDER_TARGET, format, GPU_SURFACE_VRAM, null, [level]);
        this.scanout = surface;
        this.all.add(surface);
        return surface;
    }

    resetDisplay() {
        this.display = null;
        if (this.scanout) this.release(this.scanout);
    }

    private dropKeyedCopy(surface: Surface) {
        if (surface.keyedCopy?.texture) this.backend?.destroyTexture(surface.keyedCopy);
        surface.keyedCopy = null;
    }

    clear() {
        for (const surface of this.all) this.forget(surface);
        this.palettes.clear();
    }

    // GPU_OP_D3D_DESTROY: by surface local, by local and handle, or all of a local
    destroy(local: number, handle: number, slocal: number) {
        if (slocal) {
            const surface = this.bySlocal.get(slocal);
            if (surface) this.forget(surface);
        } else if (handle) {
            const found = this.byHandle.get(`${local}:${handle}`);
            if (found) this.forget(found.surface);
        } else {
            for (const surface of [...this.all]) if (surface.local === local) this.forget(surface);
            for (const key of [...this.palettes.keys()]) if (key.startsWith(`${local}:`)) this.palettes.delete(key);
        }
    }

    // The surfaces and palettes as plain data for a saved session; the VRAM and guest memory hold their pixels
    snapshot() {
        const surfaces = [...this.all]
            .filter((surface) => surface !== this.scanout)
            .map(({ local, flags, format, kind, colorKey, levels, palette, paletteAlpha }) => ({
                local,
                flags,
                format,
                kind,
                colorKey,
                levels,
                palette,
                paletteAlpha,
            }));
        return structuredClone({ surfaces, palettes: this.palettes });
    }

    restore(snapshot: ReturnType<Surfaces['snapshot']>) {
        for (const saved of snapshot.surfaces) {
            const surface = new Surface(
                saved.local,
                saved.flags,
                saved.format,
                saved.kind,
                saved.colorKey,
                saved.levels,
            );
            surface.palette = saved.palette;
            surface.paletteAlpha = saved.paletteAlpha ?? false;
            saved.levels.forEach((level, i) => {
                this.byHandle.set(`${saved.local}:${level.handle}`, { surface, level: i });
                if (level.slocal) this.bySlocal.set(level.slocal, surface);
            });
            this.all.add(surface);
        }
        this.palettes = snapshot.palettes;
    }

    // A surface's new source color key, its texels upload again with it
    colorKey(slocal: number, key: number | null) {
        const surface = this.bySlocal.get(slocal);
        if (!surface) return;
        if (surface.colorKey === key) return;
        this.dropKeyedCopy(surface);
        surface.colorKey = key;
        surface.flags = key === null ? surface.flags & ~GPU_D3D_COLOR_KEY : surface.flags | GPU_D3D_COLOR_KEY;
    }

    find(local: number, handle: number) {
        return handle ? this.byHandle.get(`${local}:${handle}`) : undefined;
    }

    // The VRAM surfaces that overlap an area
    *overlapping(area: Area) {
        for (const surface of this.all)
            if (surface.vram && surface.areas.some((own) => overlaps(own, area))) yield surface;
    }

    // The CPU wrote an area, after the 2D engine drew into it
    cpuWrote(area: Area) {
        for (const surface of this.overlapping(area)) this.wrote(surface);
    }

    private wrote(surface: Surface) {
        surface.cpuNewer = true;
        surface.gpuNewer = false;
        surface.writes++;
    }

    // The 2D engine filled an area with a color: a render target of one level that is exactly the area gets cleared on
    // the GPU too, so both copies stay the same without an upload
    filled(area: Area, value: number) {
        const backend = this.backend;
        for (const surface of this.overlapping(area)) {
            const own = surface.areas[0];
            const exact =
                surface.levels.length === 1 &&
                own.address === area.address &&
                own.rowBytes === area.rowBytes &&
                own.rows === area.rows;
            if (
                !backend ||
                !surface.texture ||
                !(surface.flags & GPU_D3D_RENDER_TARGET) ||
                !exact ||
                surface.readback
            ) {
                this.wrote(surface);
                continue;
            }
            const [b, g, r, a] = [...decodePixel(surface.format, value)].map((channel) => channel / 255);
            backend.clear(surface, [r, g, b, a]);
            surface.cpuNewer = false;
            surface.gpuNewer = false;
        }
    }

    // GPU_OP_D3D_ACCESS: the fence to wait on before the CPU reads or writes an area, 0 when there is none
    access(area: Area, write: boolean) {
        let fence = 0;
        for (const surface of this.overlapping(area)) {
            if (surface.gpuNewer && surface.texture) {
                fence = Math.max(fence, this.readBack(surface, write));
            } else if (surface.readback) {
                surface.readback.write ||= write;
                fence = Math.max(fence, surface.readback.fence);
            } else if (write) {
                this.wrote(surface);
            }
        }
        return fence;
    }

    get reading() {
        return this.pending.size > 0;
    }

    fenceDone(fence: number) {
        // An access can cover several readbacks. Its fence covers the entire prefix.
        const oldest = this.pending.keys().next().value;
        return oldest === undefined || oldest > fence;
    }

    // Reads back what only the GPU has and waits for the readbacks, for a saved session to have it all in the VRAM
    async settle() {
        for (const surface of this.all)
            if (surface.gpuNewer && surface.texture && surface.vram) this.readBack(surface, false);
        await Promise.all(this.pending.values());
    }

    // The bytes of a level, from the VRAM or the guest memory of the process that runs
    read(surface: Surface, level: Level) {
        return this.bytes(surface, level.address, spanBytes(surface.format, level.width, level.height, level.pitch));
    }

    // Bytes of a buffer, or of a surface from its first byte on
    readRange(surface: Surface, offset: number, length: number) {
        const size = spanBytes(surface.format, surface.width, surface.height, surface.levels[0].pitch);
        if (offset < 0 || length < 0 || offset + length > size) return null;
        return this.bytes(surface, surface.levels[0].address + offset, length);
    }

    private bytes(surface: Surface, address: number, length: number) {
        return this.memory(address, length, surface.vram);
    }

    // Guest memory as Direct3D reads it: the calling process's linear addresses, or the VRAM. Every read of the
    // driver's commands goes through here, which captures record and replay.
    memory = (address: number, length: number, vram: boolean): Uint8Array | null => {
        if (!vram) return readLinear(this.cpu, address, length);
        const memory = this.cpu.devices.vga.svga_memory;
        return address + length <= memory.length ? memory.subarray(address, address + length) : null;
    };

    palette(surface: Surface) {
        return this.palettes.get(`${surface.local}:${surface.palette}`) ?? null;
    }

    // The GPU copy, created on first use and uploaded when the CPU wrote last
    gpuTexture(surface: Surface, keyed = false) {
        const backend = this.backend;
        if (!backend) return null;
        // The color key mask is a texture of its own, so the sampled color keeps its alpha. It decodes the memory,
        // which doesn't have what the GPU rendered last: no keying then.
        if (keyed && surface.gpuNewer) return null;
        if (keyed && surface.colorKey !== null) {
            const copy = (surface.keyedCopy ??= new Surface(
                surface.local,
                surface.flags,
                surface.format,
                surface.kind,
                surface.colorKey,
                surface.levels,
            ));
            copy.palette = surface.palette;
            copy.paletteAlpha = surface.paletteAlpha;
            surface = copy;
        }
        if (!surface.texture) {
            backend.createTexture(surface);
            surface.cpuNewer = !isDepth(surface.format);
        }
        if (surface.cpuNewer && !(surface.flags & GPU_D3D_Z_BUFFER))
            this.upload(surface, backend, keyed ? surface.colorKey : null);
        return surface.texture;
    }

    private upload(surface: Surface, backend: Backend, colorKey: number | null) {
        this.uploads++;
        const compressed = backend.compressed && surface.compressible();
        // Levels that can't be read now upload again next time
        let complete = true;
        for (let i = 0; i < surface.mipLevels * surface.faces; i++) {
            const level = surface.levels[i];
            const data = level && this.read(surface, level);
            if (!data) {
                complete = false;
                continue;
            }
            const [width, height] = [Math.max(1, level.width), Math.max(1, level.height)];
            const pixels = compressed
                ? data
                : surface.format === GPU_FORMAT_V8U8
                  ? decodeV8U8(data, level.pitch, width, height)
                  : decode(
                        surface.format,
                        data,
                        level.pitch,
                        width,
                        height,
                        this.palette(surface),
                        colorKey,
                        surface.paletteAlpha,
                        colorKey !== null,
                    );
            // The levels of the faces of a cube map one after the other
            backend.write(surface, i % surface.mips, Math.floor(i / surface.mips), pixels, width, height);
        }
        surface.cpuNewer = !complete;
    }

    // Copies what the GPU rendered into the VRAM: right away when the backend can, else behind a fence that completes
    // once it is there. The fence completes whatever happens, the CPU's newer writes stay.
    private readBack(surface: Surface, write: boolean) {
        const writes = surface.writes;
        const request = { fence: 0, write: write || (surface.readback?.write ?? false) };
        surface.readback = request;
        surface.gpuNewer = false;
        this.readbacks++;
        const store = ({ data, bytesPerRow }: Pixels) => {
            if (!this.all.has(surface) || surface.writes !== writes || surface.readback !== request) return;
            const level = surface.levels[0];
            const vram = this.cpu.devices.vga.svga_memory;
            encode(surface.format, data, bytesPerRow, surface.width, surface.height, vram, level.address, level.pitch);
            this.cpu.svga_mark_dirty();
        };
        const reading = this.backend!.read(surface, store);
        if (!reading) {
            if (request.write) surface.cpuNewer = true;
            surface.readback = null;
            return 0;
        }
        const fence = ++this.fence;
        request.fence = fence;
        const done = reading
            .catch((error) => console.warn('[winxp] Direct3D readback failed:', error))
            .finally(() => {
                this.pending.delete(fence);
                if (surface.readback?.fence === fence) {
                    if (surface.readback.write) surface.cpuNewer = true;
                    surface.readback = null;
                }
            });
        this.pending.set(fence, done);
        this.onReadback?.();
        return fence;
    }
}
