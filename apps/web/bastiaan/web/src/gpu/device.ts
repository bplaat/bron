/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The host side of the paravirtualized graphics adapter: executes the display driver's 2D
// commands on the VRAM while the guest waits in its port access, and keeps the 60 Hz timeline of DirectDraw's
// vertical blanks.

import { readInto, writeLinear, type GuestCpu } from '../guest-memory.ts';
import { alpha, blt, Invalid, Punt, text, type Blt, type Glyph, type Memory, type Rect, type Surface } from './blit.ts';
import { D3dHost } from './d3d/host.ts';
import {
    ALPHA_HEADER_WORDS,
    BLT_HEADER_WORDS,
    GLYPH_WORDS,
    GPU_ALPHA_PER_PIXEL,
    GPU_BLT_DEST_KEY,
    GPU_BLT_KEY_RANGES,
    GPU_BLT_MIRROR_X,
    GPU_BLT_MIRROR_Y,
    GPU_BLT_PATTERN,
    GPU_BLT_SOURCE,
    GPU_BLT_SOURCE_KEY,
    GPU_OP_ALPHA,
    GPU_OP_BLT,
    GPU_OP_D3D_SURFACE,
    GPU_OP_TEXT,
    GPU_SURFACE_VRAM,
    GPU_TEXT_OPAQUE,
    PATTERN_PIXELS,
    RECT_WORDS,
    ROP_PATCOPY,
    TEXT_HEADER_WORDS,
    V86_GPU_DONE,
    V86_GPU_INVALID,
    V86_GPU_PUNT,
    V86_GPU_VBLANK,
    XLATE_MAX,
} from './protocol.ts';

// The parts of v86 the device uses
export interface GpuCpu extends GuestCpu {
    devices: { vga: { svga_memory: Uint8Array; svga_height: number } };
    svga_mark_dirty(): void;
}

const MAX_COMMAND = 64 * 1024;
const FRAME_MS = 1000 / 60;
// Lines of the vertical blank after the visible ones, like the 45 of a 768 line mode
const BLANK_SHARE = 0.06;

// Reads the words of a command one field at a time
class Reader {
    words: Uint32Array;
    at = 0;

    constructor(words: Uint32Array) {
        this.words = words;
    }

    word() {
        if (this.at >= this.words.length) throw new Invalid('command too short');
        return this.words[this.at++];
    }

    int() {
        return this.word() | 0;
    }

    surface(): Surface {
        return {
            kind: this.word(),
            address: this.word(),
            pitch: this.int(),
            bpp: this.word(),
            width: this.word(),
            height: this.word(),
        };
    }

    rect(): Rect {
        return { left: this.int(), top: this.int(), right: this.int(), bottom: this.int() };
    }

    words32(count: number) {
        if (this.at + count > this.words.length) throw new Invalid('command too short');
        const out = this.words.slice(this.at, this.at + count);
        this.at += count;
        return out;
    }

    rects(count: number) {
        return Array.from({ length: count }, () => this.rect());
    }
}

function readBlt(read: Reader): Blt {
    if (read.words.length < BLT_HEADER_WORDS) throw new Invalid('blit header');
    const flags = read.word();
    const rop = read.word() & 0xff;
    const dst = read.surface();
    const src = read.surface();
    const dstRect = read.rect();
    const srcRect = read.rect();
    const [color, srcKey, dstKey, patternX, patternY] = [read.word(), read.word(), read.word(), read.int(), read.int()];
    const xlateCount = read.word();
    const clipCount = read.word();
    if (xlateCount > XLATE_MAX) throw new Invalid('translation table');
    const [srcHigh, dstHigh] = flags & GPU_BLT_KEY_RANGES ? [read.word(), read.word()] : [srcKey, dstKey];
    const pattern = flags & GPU_BLT_PATTERN ? read.words32(PATTERN_PIXELS) : null;
    const xlate = xlateCount ? read.words32(xlateCount) : null;
    const clips = read.rects(clipCount);
    return {
        rop,
        dst,
        dstRect,
        src: flags & GPU_BLT_SOURCE ? src : null,
        srcRect,
        color,
        pattern,
        patternX,
        patternY,
        xlate,
        srcKey: flags & GPU_BLT_SOURCE_KEY ? [srcKey, srcHigh] : null,
        dstKey: flags & GPU_BLT_DEST_KEY ? [dstKey, dstHigh] : null,
        mirrorX: (flags & GPU_BLT_MIRROR_X) !== 0,
        mirrorY: (flags & GPU_BLT_MIRROR_Y) !== 0,
        clips,
    };
}

// Executes a 2D command: the surface it drew into and the clips it drew within.
export function execute(memory: Memory, words: Uint32Array): { dst: Surface; clips: Rect[] } {
    const read = new Reader(words);
    const op = read.word();
    if (op === GPU_OP_BLT) {
        const operation = readBlt(read);
        blt(memory, operation);
        return { dst: operation.dst, clips: operation.clips };
    } else if (op === GPU_OP_TEXT) {
        if (words.length < TEXT_HEADER_WORDS) throw new Invalid('text header');
        const flags = read.word();
        const dst = read.surface();
        const [fore, back] = [read.word(), read.word()];
        const opaque = read.rect();
        const [glyphCount, clipCount] = [read.word(), read.word()];
        if (read.at + glyphCount * GLYPH_WORDS + clipCount * RECT_WORDS > words.length)
            throw new Invalid('text arrays');
        const glyphs: Glyph[] = Array.from({ length: glyphCount }, () => ({
            x: read.int(),
            y: read.int(),
            width: read.int(),
            height: read.int(),
            bits: read.word(),
        }));
        const clips = read.rects(clipCount);
        text(memory, { dst, fore, back, opaque: flags & GPU_TEXT_OPAQUE ? opaque : null, glyphs, clips });
        return { dst, clips };
    } else if (op === GPU_OP_ALPHA) {
        if (words.length < ALPHA_HEADER_WORDS) throw new Invalid('alpha header');
        const flags = read.word();
        const constant = read.word();
        const dst = read.surface();
        const src = read.surface();
        const dstRect = read.rect();
        const srcRect = read.rect();
        const clips = read.rects(read.word());
        alpha(memory, {
            dst,
            dstRect,
            src,
            srcRect,
            alpha: constant,
            perPixel: (flags & GPU_ALPHA_PER_PIXEL) !== 0,
            clips,
        });
        return { dst, clips };
    }
    throw new Invalid(`unknown operation ${op}`);
}

// The color of a blit that fills its whole destination with it, like Direct3D's clears through DirectDraw: no
// source, pattern, key or translation table and one clip, all covering the surface
function solidFill(words: Uint32Array) {
    if (words[0] !== GPU_OP_BLT || words.length < BLT_HEADER_WORDS + RECT_WORDS) return null;
    const [flags, rop] = [words[1], words[2]];
    const [width, height] = [words[7], words[8]];
    const full = (at: number) =>
        words[at] === 0 && words[at + 1] === 0 && words[at + 2] === width && words[at + 3] === height;
    const plain = !(flags & (GPU_BLT_SOURCE | GPU_BLT_PATTERN | GPU_BLT_DEST_KEY)) && rop === ROP_PATCOPY;
    return plain && full(15) && words[28] === 0 && words[29] === 1 && full(BLT_HEADER_WORDS) ? words[23] : null;
}

// The memory a command drew into: the bounds of its clips within the surface
function drawnArea(dst: Surface, clips: Rect[]) {
    const left = Math.max(0, Math.min(...clips.map((clip) => clip.left)));
    const top = Math.max(0, Math.min(...clips.map((clip) => clip.top)));
    const right = Math.min(dst.width, Math.max(...clips.map((clip) => clip.right)));
    const bottom = Math.min(dst.height, Math.max(...clips.map((clip) => clip.bottom)));
    if (right <= left || bottom <= top) return null;
    const bytes = dst.bpp >> 3;
    return {
        address: dst.address + top * dst.pitch + left * bytes,
        rowBytes: (right - left) * bytes,
        rows: bottom - top,
        pitch: dst.pitch,
    };
}

export class GpuDevice {
    cpu: GpuCpu;
    // Counters since boot: the commands, those the engine drew by operation, the declined ones of which invalid, the
    // bytes read from the guest and the scanline reads of DirectDraw's vertical blank waits
    commands = 0;
    blits = 0;
    texts = 0;
    alphas = 0;
    declined = 0;
    invalid = 0;
    bytes = 0;
    scanlines = 0;
    d3d: D3dHost;

    // Direct3D's draws, the uploads of surfaces the CPU wrote and the readbacks of what the GPU rendered
    get draws() {
        return this.d3d.draws;
    }

    get uploads() {
        return this.d3d.surfaces.uploads;
    }

    get readbacks() {
        return this.d3d.surfaces.readbacks;
    }

    constructor(cpu: GpuCpu) {
        this.cpu = cpu;
        this.d3d = new D3dHost(cpu);
    }

    memory(): Memory {
        const cpu = this.cpu;
        return {
            vram: cpu.devices.vga.svga_memory,
            read: (address, length, out) => readInto(cpu, address, length, out),
        };
    }

    // The V86_CMD_GPU backdoor command: the command at a linear address, its length in bytes
    execute(address: number, length: number) {
        if (length < 4 || length > MAX_COMMAND || length % 4) return V86_GPU_INVALID;
        const bytes = new Uint8Array(length);
        if (!readInto(this.cpu, address, length, bytes)) return V86_GPU_PUNT;
        this.commands++;
        this.bytes += length;
        const words = new Uint32Array(bytes.buffer);
        try {
            if (words[0] >= GPU_OP_D3D_SURFACE) {
                const status = this.d3d.execute(words, (index, value) =>
                    writeLinear(this.cpu, address + index * 4, new Uint8Array(new Uint32Array([value]).buffer)),
                );
                if (status === V86_GPU_INVALID) this.invalid++;
                return status;
            }
            const { dst, clips } = execute(this.memory(), words);
            this.cpu.svga_mark_dirty();
            // Direct3D uploads what the 2D engine drew into its surfaces again
            const area = dst.kind === GPU_SURFACE_VRAM && drawnArea(dst, clips);
            if (area) {
                const color = solidFill(words);
                if (color !== null) this.d3d.surfaces.filled(area, color);
                else this.d3d.surfaces.cpuWrote(area);
            }
            if (words[0] === GPU_OP_BLT) this.blits++;
            else if (words[0] === GPU_OP_TEXT) this.texts++;
            else this.alphas++;
            return V86_GPU_DONE;
        } catch (error) {
            this.declined++;
            if (error instanceof Punt) return V86_GPU_PUNT;
            // Anything else is a bug of the page, which mustn't stop the emulator in its port access
            this.invalid++;
            if (error instanceof Invalid) console.debug('[winxp] invalid display command:', error.message);
            else console.error('[winxp] display command failed:', error);
            return V86_GPU_INVALID;
        }
    }

    // The V86_CMD_GPU_FENCE backdoor command: 1 once a fence of GPU_OP_D3D_ACCESS completed
    fence(fence: number) {
        return this.d3d.surfaces.fenceDone(fence) ? 1 : 0;
    }

    // The V86_CMD_GPU_SCANLINE backdoor command: scanline in bits 0-15, frame in 16-30, blank in 31.
    scanline(now = performance.now()) {
        this.scanlines++;
        const height = this.cpu.devices.vga.svga_height || 768;
        const total = height + Math.max(1, Math.round(height * BLANK_SHARE));
        const frame = Math.floor(now / FRAME_MS);
        const line = Math.floor((now / FRAME_MS - frame) * total);
        return (line & 0xffff) | ((frame & 0x7fff) << 16) | (line >= height ? V86_GPU_VBLANK : 0);
    }
}
