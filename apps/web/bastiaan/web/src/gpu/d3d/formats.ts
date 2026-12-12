/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The surface formats of the Direct3D DDI: decoding the VRAM's pixels to BGRA8 for the GPU, which is the byte order
// of 32 bpp, and encoding rendered BGRA8 back into the VRAM's format.

import {
    GPU_FORMAT_A8,
    GPU_FORMAT_A8L8,
    GPU_FORMAT_ARGB1555,
    GPU_FORMAT_ARGB4444,
    GPU_FORMAT_ARGB8888,
    GPU_FORMAT_BUFFER,
    GPU_FORMAT_DXT1,
    GPU_FORMAT_DXT2,
    GPU_FORMAT_DXT3,
    GPU_FORMAT_DXT4,
    GPU_FORMAT_DXT5,
    GPU_FORMAT_L8,
    GPU_FORMAT_P8,
    GPU_FORMAT_RGB565,
    GPU_FORMAT_V8U8,
    GPU_FORMAT_XRGB1555,
    GPU_FORMAT_XRGB8888,
    GPU_FORMAT_Z16,
    GPU_FORMAT_Z24S8,
    GPU_FORMAT_Z24X8,
} from '../protocol.ts';

export const isDxt = (format: number) => format >= GPU_FORMAT_DXT1 && format <= GPU_FORMAT_DXT5;
export const isDepth = (format: number) => format >= GPU_FORMAT_Z16 && format <= GPU_FORMAT_Z24S8;
export const hasStencil = (format: number) => format === GPU_FORMAT_Z24S8;
export const dxtBlockBytes = (format: number) => (format === GPU_FORMAT_DXT1 ? 8 : 16);

// Formats whose alpha channel is real, the others read as opaque
export const hasAlpha = (format: number) =>
    [GPU_FORMAT_ARGB1555, GPU_FORMAT_ARGB4444, GPU_FORMAT_ARGB8888, GPU_FORMAT_A8L8, GPU_FORMAT_A8].includes(format) ||
    isDxt(format);

export function bytesPerPixel(format: number) {
    switch (format) {
        case GPU_FORMAT_P8:
        case GPU_FORMAT_L8:
        case GPU_FORMAT_A8:
            return 1;
        case GPU_FORMAT_RGB565:
        case GPU_FORMAT_XRGB1555:
        case GPU_FORMAT_ARGB1555:
        case GPU_FORMAT_ARGB4444:
        case GPU_FORMAT_A8L8:
        case GPU_FORMAT_V8U8:
        case GPU_FORMAT_Z16:
            return 2;
        case GPU_FORMAT_XRGB8888:
        case GPU_FORMAT_ARGB8888:
        case GPU_FORMAT_Z24X8:
        case GPU_FORMAT_Z24S8:
            return 4;
        default:
            return 0;
    }
}

export const knownFormat = (format: number) =>
    isDxt(format) || bytesPerPixel(format) > 0 || format === GPU_FORMAT_BUFFER;

// The bytes a surface spans from its address: DXT blocks are linear, rows are `pitch` apart
export function spanBytes(format: number, width: number, height: number, pitch: number) {
    if (format === GPU_FORMAT_BUFFER) return width;
    if (isDxt(format)) return Math.ceil(width / 4) * Math.ceil(height / 4) * dxtBlockBytes(format);
    return Math.max(0, height - 1) * Math.abs(pitch) + width * bytesPerPixel(format);
}

const expand5 = (v: number) => (v << 3) | (v >> 2);
const expand6 = (v: number) => (v << 2) | (v >> 4);

// One pixel of `format` at `value` as BGRA into `out` at `at`
function pixel(
    format: number,
    value: number,
    out: Uint8Array,
    at: number,
    palette: Uint8Array | null,
    paletteAlpha = false,
) {
    let b = 0;
    let g = 0;
    let r = 0;
    let a = 255;
    switch (format) {
        case GPU_FORMAT_P8:
            if (palette) {
                const entry = value * 4;
                b = palette[entry];
                g = palette[entry + 1];
                r = palette[entry + 2];
                if (paletteAlpha) a = palette[entry + 3];
            }
            break;
        case GPU_FORMAT_RGB565:
            r = expand5(value >> 11);
            g = expand6((value >> 5) & 63);
            b = expand5(value & 31);
            break;
        case GPU_FORMAT_XRGB1555:
        case GPU_FORMAT_ARGB1555:
            r = expand5((value >> 10) & 31);
            g = expand5((value >> 5) & 31);
            b = expand5(value & 31);
            if (format === GPU_FORMAT_ARGB1555) a = value & 0x8000 ? 255 : 0;
            break;
        case GPU_FORMAT_ARGB4444:
            a = (value >> 12) * 17;
            r = ((value >> 8) & 15) * 17;
            g = ((value >> 4) & 15) * 17;
            b = (value & 15) * 17;
            break;
        case GPU_FORMAT_XRGB8888:
        case GPU_FORMAT_ARGB8888:
            b = value & 255;
            g = (value >> 8) & 255;
            r = (value >> 16) & 255;
            if (format === GPU_FORMAT_ARGB8888) a = value >>> 24;
            break;
        case GPU_FORMAT_L8:
            r = g = b = value;
            break;
        case GPU_FORMAT_A8L8:
            r = g = b = value & 255;
            a = value >> 8;
            break;
        case GPU_FORMAT_A8:
            a = value;
            break;
    }
    out[at] = b;
    out[at + 1] = g;
    out[at + 2] = r;
    out[at + 3] = a;
}

// One pixel value of `format` as BGRA, like a fill color
export function decodePixel(format: number, value: number) {
    const out = new Uint8Array(4);
    pixel(format, value, out, 0, null);
    return out;
}

// The bits of a pixel that hold its color, which color keys compare
function colorBits(format: number) {
    switch (format) {
        case GPU_FORMAT_XRGB8888:
        case GPU_FORMAT_ARGB8888:
            return 0xffffff;
        case GPU_FORMAT_XRGB1555:
        case GPU_FORMAT_ARGB1555:
            return 0x7fff;
        case GPU_FORMAT_ARGB4444:
            return 0xfff;
        case GPU_FORMAT_A8L8:
            return 0xff;
        default:
            return 0xffffffff;
    }
}

// The 565 endpoints of a DXT color block as BGRA, with the two or three in between
function dxtColors(src: Uint8Array, at: number, fourColors: boolean) {
    const c0 = src[at] | (src[at + 1] << 8);
    const c1 = src[at + 2] | (src[at + 3] << 8);
    const rgb = (c: number) => [expand5(c & 31), expand6((c >> 5) & 63), expand5(c >> 11)];
    const [p, q] = [rgb(c0), rgb(c1)];
    const colors = [
        [...p, 255],
        [...q, 255],
    ];
    if (c0 > c1 || fourColors) {
        colors.push([...p.map((v, i) => Math.round((2 * v + q[i]) / 3)), 255]);
        colors.push([...p.map((v, i) => Math.round((v + 2 * q[i]) / 3)), 255]);
    } else {
        colors.push([...p.map((v, i) => (v + q[i]) >> 1), 255]);
        colors.push([0, 0, 0, 0]);
    }
    return colors;
}

// DXT blocks decoded to BGRA rows of `width` pixels
function decodeDxt(format: number, src: Uint8Array, width: number, height: number) {
    const out = new Uint8Array(width * height * 4);
    const blockBytes = dxtBlockBytes(format);
    const across = Math.ceil(width / 4);
    for (let by = 0; by < Math.ceil(height / 4); by++) {
        for (let bx = 0; bx < across; bx++) {
            const at = (by * across + bx) * blockBytes;
            if (at + blockBytes > src.length) return out;
            const colorAt = format === GPU_FORMAT_DXT1 ? at : at + 8;
            const colors = dxtColors(src, colorAt, format !== GPU_FORMAT_DXT1);
            const alphas = new Uint8Array(16).fill(255);
            if (format === GPU_FORMAT_DXT2 || format === GPU_FORMAT_DXT3) {
                for (let i = 0; i < 16; i++) alphas[i] = ((src[at + (i >> 1)] >> ((i & 1) * 4)) & 15) * 17;
            } else if (format === GPU_FORMAT_DXT4 || format === GPU_FORMAT_DXT5) {
                const [a0, a1] = [src[at], src[at + 1]];
                const table = [a0, a1];
                for (let i = 1; i < (a0 > a1 ? 7 : 5); i++) {
                    const steps = a0 > a1 ? 7 : 5;
                    table.push(Math.round(((steps - i) * a0 + i * a1) / steps));
                }
                if (a0 <= a1) table.push(0, 255);
                let bits = 0;
                for (let i = 0; i < 6; i++) bits += src[at + 2 + i] * 2 ** (8 * i);
                for (let i = 0; i < 16; i++) alphas[i] = table[Math.floor(bits / 2 ** (3 * i)) & 7];
            }
            const indices =
                src[colorAt + 4] | (src[colorAt + 5] << 8) | (src[colorAt + 6] << 16) | (src[colorAt + 7] << 24);
            for (let i = 0; i < 16; i++) {
                const [x, y] = [bx * 4 + (i & 3), by * 4 + (i >> 2)];
                if (x >= width || y >= height) continue;
                const [b, g, r, a] = colors[(indices >>> (2 * i)) & 3];
                out.set([b, g, r, Math.min(a, alphas[i])], (y * width + x) * 4);
            }
        }
    }
    return out;
}

// A surface's pixels as tightly packed BGRA rows. Pixels of the color of `key` become transparent with their color
// kept.
export function decode(
    format: number,
    src: Uint8Array,
    pitch: number,
    width: number,
    height: number,
    palette: Uint8Array | null = null,
    key: number | null = null,
    paletteAlpha = false,
    keyMask = false,
) {
    if (isDxt(format)) return decodeDxt(format, src, width, height);
    const out = new Uint8Array(width * height * 4);
    // 32 bpp is already BGRA: rows copied, the alpha of XRGB made opaque
    if ((format === GPU_FORMAT_XRGB8888 || format === GPU_FORMAT_ARGB8888) && key === null) {
        for (let y = 0; y < height; y++) out.set(src.subarray(y * pitch, y * pitch + width * 4), y * width * 4);
        if (format === GPU_FORMAT_XRGB8888) {
            const pixels = new Uint32Array(out.buffer);
            for (let i = 0; i < pixels.length; i++) pixels[i] |= 0xff000000;
        }
        return out;
    }
    const size = bytesPerPixel(format);
    const mask = colorBits(format);
    const keyed = key === null ? null : (key & mask) >>> 0;
    for (let y = 0; y < height; y++) {
        const row = y * pitch;
        for (let x = 0; x < width; x++) {
            const at = row + x * size;
            let value = src[at];
            if (size === 2) value |= src[at + 1] << 8;
            else if (size === 4) value = (value | (src[at + 1] << 8) | (src[at + 2] << 16) | (src[at + 3] << 24)) >>> 0;
            const to = (y * width + x) * 4;
            if (!keyMask) pixel(format, value, out, to, palette, paletteAlpha);
            if (keyed !== null && (value & mask) >>> 0 === keyed) out[to + 3] = 0;
            else if (keyMask) out[to + 3] = 255;
        }
    }
    return out;
}

// V8U8 bump maps as signed RG pairs
export function decodeV8U8(src: Uint8Array, pitch: number, width: number, height: number) {
    const out = new Uint8Array(width * height * 2);
    for (let y = 0; y < height; y++) out.set(src.subarray(y * pitch, y * pitch + width * 2), y * width * 2);
    return out;
}

// Rendered BGRA rows into a surface of `format`, for the formats a render target can have
export function encode(
    format: number,
    src: Uint8Array,
    srcPitch: number,
    width: number,
    height: number,
    dst: Uint8Array,
    dstAt: number,
    dstPitch: number,
) {
    for (let y = 0; y < height; y++) {
        const from = y * srcPitch;
        const to = dstAt + y * dstPitch;
        if (format === GPU_FORMAT_XRGB8888 || format === GPU_FORMAT_ARGB8888) {
            dst.set(src.subarray(from, from + width * 4), to);
            continue;
        }
        for (let x = 0; x < width; x++) {
            const at = from + x * 4;
            const b = src[at];
            const g = src[at + 1];
            const r = src[at + 2];
            const a = src[at + 3];
            let value;
            if (format === GPU_FORMAT_RGB565) value = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
            else if (format === GPU_FORMAT_ARGB4444)
                value = ((a >> 4) << 12) | ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4);
            else value = (a >= 128 ? 0x8000 : 0) | ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3);
            dst[to + x * 2] = value & 255;
            dst[to + x * 2 + 1] = value >> 8;
        }
    }
}

export function depthFormat(format: number): GPUTextureFormat {
    if (format === GPU_FORMAT_Z16) return 'depth16unorm';
    if (format === GPU_FORMAT_Z24S8) return 'depth24plus-stencil8';
    return 'depth24plus';
}
