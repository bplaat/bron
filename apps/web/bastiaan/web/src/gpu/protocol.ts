/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The 2D command protocol of the display driver, see winxp-image/guest/src/gpu.rs for the layouts. A test keeps
// these constants equal to the Rust ones.

export const V86_CMD_GPU = 0x8610;
export const V86_CMD_GPU_SCANLINE = 0x8611;

export const V86_GPU_DONE = 0;
export const V86_GPU_PUNT = 1;
export const V86_GPU_INVALID = 2;
export const V86_GPU_VBLANK = 0x80000000;

export const GPU_SURFACE_VRAM = 0;
export const GPU_SURFACE_GUEST = 1;
export const SURFACE_WORDS = 6;
export const RECT_WORDS = 4;

export const GPU_OP_BLT = 1;
export const GPU_OP_TEXT = 2;
export const GPU_OP_ALPHA = 3;

export const GPU_BLT_SOURCE = 0x1;
export const GPU_BLT_PATTERN = 0x2;
export const GPU_BLT_SOURCE_KEY = 0x4;
export const GPU_BLT_DEST_KEY = 0x8;
export const GPU_BLT_MIRROR_X = 0x10;
export const GPU_BLT_MIRROR_Y = 0x20;
export const GPU_BLT_KEY_RANGES = 0x40;
export const GPU_TEXT_OPAQUE = 0x1;
export const GPU_ALPHA_PER_PIXEL = 0x1;

export const BLT_HEADER_WORDS = 30;
export const TEXT_HEADER_WORDS = 16;
export const ALPHA_HEADER_WORDS = 24;
export const GLYPH_WORDS = 5;
export const PATTERN_PIXELS = 64;
export const XLATE_MAX = 256;

export const ROP_SRCCOPY = 0xcc;
export const ROP_PATCOPY = 0xf0;

// Direct3D, see guest/src/gpu.rs for the layouts
export const V86_CMD_GPU_FENCE = 0x8612;

export const GPU_OP_D3D_SURFACE = 16;
export const GPU_OP_D3D_DESTROY = 17;
export const GPU_OP_D3D_CONTEXT = 18;
export const GPU_OP_D3D_CONTEXT_DESTROY = 19;
export const GPU_OP_D3D_DRAW = 20;
export const GPU_OP_D3D_CLEAR = 21;
export const GPU_OP_D3D_ACCESS = 22;
export const GPU_OP_D3D_COLOR_KEY = 23;
export const GPU_OP_D3D_PRESENT = 24;
export const GPU_OP_D3D_PRESENT_BLT = 25;
export const GPU_OP_D3D_RESET_DISPLAY = 26;

export const GPU_D3D_TEXTURE = 0x1;
export const GPU_D3D_RENDER_TARGET = 0x2;
export const GPU_D3D_Z_BUFFER = 0x4;
export const GPU_D3D_COLOR_KEY = 0x8;
export const GPU_D3D_BUFFER = 0x10;
export const GPU_D3D_CUBE = 0x20;

export const D3D_SURFACE_HEADER_WORDS = 13;
export const D3D_LEVEL_WORDS = 6;
export const D3D_MAX_LEVELS = 72;
export const D3D_DRAW_WORDS = 10;
export const D3D_DRAW_ERROR = 9;
export const D3D_CLEAR_WORDS = 8;
export const D3D_ACCESS_WORDS = 7;
export const D3D_ACCESS_FENCE = 4;

export const GPU_FORMAT_P8 = 1;
export const GPU_FORMAT_RGB565 = 2;
export const GPU_FORMAT_XRGB1555 = 3;
export const GPU_FORMAT_ARGB1555 = 4;
export const GPU_FORMAT_ARGB4444 = 5;
export const GPU_FORMAT_XRGB8888 = 6;
export const GPU_FORMAT_ARGB8888 = 7;
export const GPU_FORMAT_L8 = 8;
export const GPU_FORMAT_A8L8 = 9;
export const GPU_FORMAT_A8 = 10;
export const GPU_FORMAT_V8U8 = 11;
export const GPU_FORMAT_DXT1 = 12;
export const GPU_FORMAT_DXT2 = 13;
export const GPU_FORMAT_DXT3 = 14;
export const GPU_FORMAT_DXT4 = 15;
export const GPU_FORMAT_DXT5 = 16;
export const GPU_FORMAT_Z16 = 17;
export const GPU_FORMAT_Z24X8 = 18;
export const GPU_FORMAT_Z24S8 = 19;
export const GPU_FORMAT_BUFFER = 20;
