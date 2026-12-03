/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Every backend renders the same draws in the browser: render.html runs them through the Direct3D host on its WebGPU
// or WebGL2, and these tests check the pixels it reads back

import { expect, test, type Page } from '@playwright/test';
import { OP } from '../src/gpu/d3d/dp2.ts';
import { CULL, FOG, RS, SHADE, TA, TOP, TSS } from '../src/gpu/d3d/state.ts';
import * as P from '../src/gpu/protocol.ts';
import { Commands } from '../test/gpu/d3d/helpers.ts';
import { BACKENDS, open } from './backends.ts';
import { SIZE, TARGET, TARGET16, TEXTURE, ZBUFFER } from './render-target.ts';

// The target's pixels after a draw, at x, y as 0xRRGGBB
async function draw(page: Page, commands: Commands, fvf: number, vertices: Commands, count: number, target = TARGET) {
    const args = [commands.bytes, fvf, vertices.bytes, count, target] as const;
    const pixels = await page.evaluate(([c, f, v, n, t]) => window.d3d!.draw(c, f, v, n, t), args);
    return (x: number, y: number) => hex(pixels[y * SIZE + x]);
}

const hex = (color: number) => color.toString(16).padStart(6, '0');

// The colors a and b mixed as a * f + b * (1 - f), per channel
const mix = (a: number, b: number, f: number) =>
    [16, 8, 0].reduce(
        (color, shift) => color | (Math.round(((a >> shift) & 255) * f + ((b >> shift) & 255) * (1 - f)) << shift),
        0,
    );

// A pixel as 0xRRGGBB within `tolerance` of each channel of `expected`
function expectColor(actual: string, expected: number, message: string, tolerance = 3) {
    const value = parseInt(actual, 16);
    const near = [16, 8, 0].every(
        (shift) => Math.abs(((value >> shift) & 255) - ((expected >> shift) & 255)) <= tolerance,
    );
    expect(near ? hex(expected) : actual, message).toBe(hex(expected));
}

// Registers a texture of rows of pixel bytes, its handle
async function texture(page: Page, format: number, width: number, height: number, bytes: number[], colorKey?: number) {
    const args = [format, width, height, bytes, colorKey ?? null] as const;
    return page.evaluate(([f, w, h, b, k]) => window.d3d!.texture(f, w, h, b, k ?? undefined), args);
}

// Little endian bytes of 16 and 32 bit pixels
const pixels16 = (...values: number[]) => values.reduce((bytes, value) => bytes.u16(value), new Commands()).bytes;
const pixels32 = (...values: number[]) => values.reduce((bytes, value) => bytes.u32(value), new Commands()).bytes;
// A float render state's dword
const float = (value: number) => new Uint32Array(new Float32Array([value]).buffer)[0];

// D3DFVF_TLVERTEX of DirectX 6: XYZRHW, DIFFUSE, SPECULAR and TEX1
const FVF_TLVERTEX = 0x4 | 0x40 | 0x80 | 0x100;
// D3DTEXTUREBLEND and D3DBLEND values
const TBLEND = { DECAL: 1, MODULATE: 2, MODULATEALPHA: 4, COPY: 7 };
const BLEND = { SRCALPHA: 5, INVSRCALPHA: 6 };
const CMP_LESSEQUAL = 4;
const ADDRESS_CLAMP = 3;

// A screen rectangle as the four D3DTLVERTEX of a triangle strip, the texture spanning it
function quad(
    vertices: Commands,
    [left, top, right, bottom]: number[],
    { z = 0.5, rhw = 1, diffuse = 0xffffffff, specular = 0xff000000 } = {},
) {
    for (const [x, y, u, v] of [
        [left, top, 0, 0],
        [right, top, 1, 0],
        [left, bottom, 0, 1],
        [right, bottom, 1, 1],
    ])
        vertices.f32(x, y, z, rhw).u32(diffuse).u32(specular).f32(u, v);
}

// Triangle strips of the quads, four vertices each from the first on
function strips(commands: Commands, first: number, count: number) {
    for (let i = first; i < first + count; i++) commands.op(OP.TRIANGLESTRIP, 2).u16(i * 4);
    return commands;
}

const FULL = [0, 0, SIZE, SIZE];
// The texels of a 2x2 texture across the screen
const TEXELS = [
    [16, 16],
    [48, 16],
    [16, 48],
    [48, 48],
] as const;

// A browser without a backend would skip every case below
test('the browser has a Direct3D backend', async ({ page }) => {
    const available = [];
    for (const backend of BACKENDS) if (await open(page, backend)) available.push(backend);
    expect(available, 'WebGPU or WebGL2').not.toEqual([]);
});

test('WebGL2 preserves the Direct3D depth range without EXT_clip_control', async ({ page }) => {
    await page.addInitScript(() => {
        const getExtension = WebGL2RenderingContext.prototype.getExtension as (
            this: WebGL2RenderingContext,
            name: string,
        ) => unknown;
        Object.defineProperty(WebGL2RenderingContext.prototype, 'getExtension', {
            value(this: WebGL2RenderingContext, name: string) {
                return name === 'EXT_clip_control' ? null : getExtension.call(this, name);
            },
        });
    });
    test.skip((await open(page, 'WebGL2')) === null, 'no WebGL2 in this browser');
    const commands = new Commands()
        .op(OP.SETRENDERTARGET, 1)
        .u32(TARGET16)
        .u32(ZBUFFER)
        .clear(0xff000000, SIZE, SIZE)
        .states(RS.CULLMODE, CULL.NONE, RS.LIGHTING, 0, RS.ZENABLE, 1, RS.ZWRITEENABLE, 1, RS.ZFUNC, CMP_LESSEQUAL);
    const vertices = new Commands();
    quad(vertices, FULL, { z: 0.2, diffuse: 0xff00ff00 });
    quad(vertices, FULL, { z: 0.8, diffuse: 0xffff0000 });
    const pixel = await draw(page, strips(commands, 0, 2), FVF_TLVERTEX, vertices, 8, TARGET16);
    expect(pixel(32, 32)).toBe('00ff00');
});

for (const backend of BACKENDS) {
    for (const native of [true, false]) {
        test(`${backend} clips triangles against user planes ${native ? 'when available' : 'in the shader fallback'}`, async ({
            page,
        }) => {
            if (!native) {
                await page.addInitScript(() => {
                    const getExtension = WebGL2RenderingContext.prototype.getExtension as (
                        this: WebGL2RenderingContext,
                        name: string,
                    ) => unknown;
                    Object.defineProperty(WebGL2RenderingContext.prototype, 'getExtension', {
                        value(this: WebGL2RenderingContext, name: string) {
                            return name === 'WEBGL_clip_cull_distance' ? null : getExtension.call(this, name);
                        },
                    });
                    if (typeof GPUAdapter !== 'undefined') {
                        const request = GPUAdapter.prototype.requestDevice;
                        GPUAdapter.prototype.requestDevice = function (descriptor) {
                            const requiredFeatures = [...(descriptor?.requiredFeatures ?? [])].filter(
                                (name) => name !== 'clip-distances',
                            );
                            return request.call(this, { ...descriptor, requiredFeatures });
                        };
                    }
                });
            }
            test.skip((await open(page, backend)) === null, `no ${backend} in this browser`);
            const commands = new Commands()
                .clear(0xff102030, SIZE, SIZE)
                .states(RS.CULLMODE, CULL.NONE, RS.ZENABLE, 0, RS.LIGHTING, 0, RS.CLIPPLANEENABLE, 1 << 5)
                .op(OP.SETCLIPPLANE, 1)
                .u32(5)
                .f32(1, 0, 0, 0)
                .op(OP.TRIANGLESTRIP, 2)
                .u16(0);
            const vertices = new Commands();
            for (const [x, y] of [
                [-1, 1],
                [1, 1],
                [-1, -1],
                [1, -1],
            ]) {
                vertices.f32(x, y, 0.5).u32(0xff00ff00);
            }
            const pixel = await draw(page, commands, 0x42, vertices, 4);
            expect(pixel(16, 32)).toBe('102030');
            expect(pixel(48, 32)).toBe('00ff00');
        });
    }
}

for (const backend of BACKENDS) {
    test.describe(`Direct3D rendering with ${backend}`, () => {
        test.beforeEach(async ({ page }) => {
            test.skip((await open(page, backend)) === null, `no ${backend} in this browser`);
        });

        test('pretransformed triangles are culled by their winding on the screen', async ({ page }) => {
            const vertices = new Commands();
            const v = (x: number, y: number, color: number) => vertices.f32(x, y, 0.5, 1).u32(color);
            // Clockwise stays with CULL_CCW, counter-clockwise goes
            v(4, 4, 0xffff0000);
            v(40, 4, 0xffff0000);
            v(4, 40, 0xffff0000);
            v(60, 60, 0xff00ff00);
            v(60, 24, 0xff00ff00);
            v(24, 60, 0xff00ff00);
            const commands = new Commands()
                .clear(0xff102030, SIZE, SIZE)
                .states(RS.LIGHTING, 0, RS.CULLMODE, 3)
                .op(OP.TRIANGLELIST, 2)
                .u16(0);
            const pixel = await draw(page, commands, 0x4 | 0x40, vertices, 6);
            expect(pixel(1, 63)).toBe('102030');
            expect(pixel(8, 8)).toBe('ff0000');
            expect(pixel(55, 55)).toBe('102030');
        });

        test('WRAP7 interpolates coordinate set 7 across both texture seams', async ({ page }) => {
            const red = 0xff0000;
            const green = 0x00ff00;
            const blue = 0x0000ff;
            const texels = Array.from({ length: 16 }, (_, i) =>
                i < 4 || i >= 12 ? (i % 4 === 0 ? green : i % 4 === 3 ? red : blue) : blue,
            );
            const handle = await texture(page, P.GPU_FORMAT_XRGB8888, 4, 4, pixels32(...texels));
            const commands = new Commands()
                .clear(0xff000000, SIZE, SIZE)
                .states(RS.CULLMODE, CULL.NONE, RS.ZENABLE, 0, RS.SHADEMODE, SHADE.FLAT, RS.WRAP0, 3)
                .op(OP.TEXTURESTAGESTATE, 4)
                .u16(0)
                .u16(TSS.TEXTUREMAP)
                .u32(handle)
                .u16(0)
                .u16(TSS.TEXCOORDINDEX)
                .u32(7)
                .u16(0)
                .u16(TSS.ADDRESSU)
                .u32(ADDRESS_CLAMP)
                .u16(0)
                .u16(TSS.ADDRESSV)
                .u32(ADDRESS_CLAMP);
            strips(commands, 0, 1);
            commands.states(RS.WRAP0 + 7, 3);
            strips(commands, 1, 1);
            const vertices = new Commands();
            for (const top of [0, SIZE / 2]) {
                for (const [x, y, u, v] of [
                    [0, top, 0.875, 0.875],
                    [SIZE, top, 0.125, 0.875],
                    [0, top + SIZE / 2, 0.875, 0.125],
                    [SIZE, top + SIZE / 2, 0.125, 0.125],
                ]) {
                    vertices.f32(x, y, 0.5, 1, ...new Array<number>(14).fill(0.5), u, v);
                }
            }
            const pixel = await draw(page, commands, 0x4 | 0x800, vertices, 8);
            expect(pixel(20, 12)).toBe(hex(blue));
            expect(pixel(44, 20)).toBe(hex(blue));
            expect(pixel(20, 44)).toBe(hex(red));
            expect(pixel(44, 52)).toBe(hex(green));
        });

        test('texture wrapping uses the generated coordinates after the texture matrix', async ({ page }) => {
            const red = 0xff0000;
            const green = 0x00ff00;
            const blue = 0x0000ff;
            const handle = await texture(page, P.GPU_FORMAT_XRGB8888, 4, 1, pixels32(green, blue, blue, red));
            const commands = new Commands()
                .clear(0xff000000, SIZE, SIZE)
                .states(RS.LIGHTING, 0, RS.ZENABLE, 0, RS.CULLMODE, CULL.NONE, RS.WRAP0, 1)
                // Generate coordinates from eye-space positions, mapping X from [-1, 1] to [0.875, 0.125].
                .op(OP.SETTRANSFORM, 1)
                .u32(16)
                .f32(-0.375, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0.5, 0.5, 0, 1)
                .op(OP.TEXTURESTAGESTATE, 3)
                .u16(0)
                .u16(TSS.TEXTUREMAP)
                .u32(handle)
                .u16(0)
                .u16(TSS.TEXCOORDINDEX)
                .u32(0x20000)
                .u16(0)
                .u16(TSS.TEXTURETRANSFORMFLAGS)
                .u32(2);
            strips(commands, 0, 1);
            const vertices = new Commands();
            for (const [x, y] of [
                [-1, 1],
                [1, 1],
                [-1, -1],
                [1, -1],
            ])
                vertices.f32(x, y, 0.5);
            const pixel = await draw(page, commands, 0x2, vertices, 4);
            expect(pixel(20, 32)).toBe(hex(red));
            expect(pixel(44, 32)).toBe(hex(green));
        });

        test('lit, textured and depth tested vertices go through the transforms', async ({ page }) => {
            const commands = new Commands().clear(0xff000000, SIZE, SIZE);
            for (const type of [1, 2, 3])
                commands.op(OP.SETTRANSFORM, 1).u32(type).f32(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
            // A grey material lit straight on by a white directional light, the texture modulates it
            commands.op(OP.SETMATERIAL, 1).f32(0.5, 0.5, 0.5, 1, ...new Array(13).fill(0));
            commands
                .op(OP.SETLIGHT, 2)
                .u32(0)
                .u32(2)
                .u32(3)
                .f32(1, 1, 1, 1, ...new Array(8).fill(0), 0, 0, 0, 0, 0, 1, 100, 1, 1, 0, 0, 0, 0);
            commands.u32(0).u32(0);
            commands.states(RS.LIGHTING, 1, RS.CULLMODE, 1, RS.DIFFUSEMATERIALSOURCE, 0, RS.ZENABLE, 1);
            commands.op(OP.TEXTURESTAGESTATE, 1).u16(0).u16(TSS.TEXTUREMAP).u32(TEXTURE);
            // A full screen quad at depth 0.5, then a red one behind it at 0.7
            commands.op(OP.TRIANGLESTRIP, 2).u16(0).op(OP.TRIANGLESTRIP, 2).u16(4);
            const vertices = new Commands();
            const v = (x: number, y: number, z: number, color: number, u: number, w: number) =>
                vertices.f32(x, y, z, 0, 0, -1).u32(color).f32(u, w);
            for (const [z, color] of [
                [0.5, 0xffffffff],
                [0.7, 0xffff0000],
            ])
                for (const [x, y, u, w] of [
                    [-1, 1, 0, 0],
                    [1, 1, 1, 0],
                    [-1, -1, 0, 1],
                    [1, -1, 1, 1],
                ])
                    v(x, y, z, color, u, w);
            const pixel = await draw(page, commands, 0x2 | 0x10 | 0x40 | 0x100, vertices, 8);
            expect(pixel(48, 8), 'white texel times the grey light').toBe('808080');
            expect(pixel(48, 48), 'blue texel times the grey light').toBe('000080');
        });

        test('a cube map on texture stage 7 selects the face by direction', async ({ page }) => {
            const red = 0xff0000;
            const green = 0x00ff00;
            const handle = await page.evaluate(
                (colors) => window.d3d!.cubeTexture(colors),
                [red, green, 0x0000ff, 0xffffff, 0xffff00, 0xff00ff],
            );
            const commands = new Commands()
                .clear(0xff000000, SIZE, SIZE)
                .states(RS.CULLMODE, CULL.NONE, RS.ZENABLE, 0)
                .op(OP.TEXTURESTAGESTATE, 18);
            const stage = (i: number, state: number, value: number) => commands.u16(i).u16(state).u32(value);
            for (let i = 0; i < 8; i++) {
                stage(i, TSS.COLOROP, TOP.SELECTARG1);
                stage(i, TSS.COLORARG1, i === 7 ? TA.TEXTURE : TA.CURRENT);
            }
            stage(7, TSS.TEXTUREMAP, handle);
            stage(7, TSS.TEXCOORDINDEX, 0);
            strips(commands, 0, 2);
            const vertices = new Commands();
            for (const [left, right, direction] of [
                [0, 32, 1],
                [32, SIZE, -1],
            ]) {
                for (const [x, y] of [
                    [left, 0],
                    [right, 0],
                    [left, SIZE],
                    [right, SIZE],
                ]) {
                    vertices.f32(x, y, 0.5, 1, direction, 0, 0);
                }
            }
            // XYZRHW with one three-component texture coordinate.
            const pixel = await draw(page, commands, 0x4 | 0x100 | 0x10000, vertices, 8);
            expect(pixel(16, 32)).toBe(hex(red));
            expect(pixel(48, 32)).toBe(hex(green));
        });

        test('DirectX 8 streams step by their stride, not by what the declaration reads', async ({ page }) => {
            const SHADER = 3;
            // Stream 0: the position and diffuse color, then a dword the declaration skips over by its stride
            const declaration = [1 << 29, (2 << 29) | (2 << 16), (2 << 29) | (4 << 16) | 5, 0xffffffff];
            const commands = new Commands().clear(0xff000000, SIZE, SIZE);
            commands
                .op(OP.CREATEVERTEXSHADER, 1)
                .u32(SHADER)
                .u32(declaration.length * 4)
                .u32(0);
            for (const token of declaration) commands.u32(token);
            commands.op(OP.SETVERTEXSHADER, 1).u32(SHADER);
            commands.op(OP.SETSTREAMSOURCEUM, 1).u32(0).u32(20);
            commands.states(RS.LIGHTING, 0, RS.CULLMODE, 1, RS.ZENABLE, 0);
            commands.op(OP.TEXTURESTAGESTATE, 1).u16(0).u16(TSS.TEXTUREMAP).u32(0);
            commands.op(OP.DRAWPRIMITIVE, 1).u32(4).u32(0).u32(1);
            const vertices = new Commands();
            for (const [x, y] of [
                [-1, 1],
                [3, 1],
                [-1, -3],
            ])
                vertices.f32(x, y, 0.5).u32(0xff00ff00).u32(0xdeadbeef);
            const pixel = await draw(page, commands, 0, vertices, 3);
            expect(pixel(32, 32)).toBe('00ff00');
            expect(pixel(63, 63)).toBe('00ff00');
        });

        // What a DirectX 6 Retained Mode game (LEGO Rock Raiders) sends through the runtime of Windows XP: D3DTLVERTEX
        // triangles that the runtime transformed and lit, with the texture states of DirectX 5 and 6
        test.describe('DirectX 6 pretransformed vertices', () => {
            // The render states of a textured DirectX 6 draw, without culling and Z
            const legacy = (handle: number, blend = TBLEND.MODULATE) =>
                new Commands()
                    .clear(0xff000000, SIZE, SIZE)
                    .states(RS.CULLMODE, CULL.NONE, RS.ZENABLE, 0, RS.TEXTUREHANDLE, handle, RS.TEXTUREMAPBLEND, blend);
            const blending = [RS.ALPHABLENDENABLE, 1, RS.SRCBLEND, BLEND.SRCALPHA, RS.DESTBLEND, BLEND.INVSRCALPHA];

            test('MODULATE multiplies the texture of TEXTUREHANDLE by the diffuse color', async ({ page }) => {
                const handle = await texture(
                    page,
                    P.GPU_FORMAT_ARGB8888,
                    2,
                    2,
                    pixels32(0xffff8040, 0xff40ff80, 0xff8040ff, 0xffffffff),
                );
                const vertices = new Commands();
                quad(vertices, FULL, { diffuse: 0xff808080 });
                const pixel = await draw(page, strips(legacy(handle), 0, 1), FVF_TLVERTEX, vertices, 4);
                const expected = [0x804020, 0x208040, 0x402080, 0x808080];
                TEXELS.forEach(([x, y], i) => expectColor(pixel(x, y), expected[i], `texel ${i}`));
            });

            test('MODULATE, MODULATEALPHA, DECAL and COPY take the documented colors and alphas', async ({ page }) => {
                // Half transparent texels and diffuse colors, blended over black
                const handle = await texture(page, P.GPU_FORMAT_ARGB8888, 1, 1, pixels32(0x80ff8040));
                const commands = legacy(handle).states(...blending);
                const vertices = new Commands();
                const blends = [TBLEND.MODULATE, TBLEND.MODULATEALPHA, TBLEND.DECAL, TBLEND.COPY];
                blends.forEach((blend, i) => {
                    quad(vertices, [i * 16, 0, i * 16 + 16, SIZE], { diffuse: 0x80808080 });
                    strips(commands.states(RS.TEXTUREMAPBLEND, blend), i, 1);
                });
                const pixel = await draw(page, commands, FVF_TLVERTEX, vertices, 16);
                // MODULATE: the texture's alpha; MODULATEALPHA: the texture's times the diffuse alpha; DECAL and COPY:
                // the texel as it is
                expectColor(pixel(8, 32), 0x402010, 'MODULATE');
                expectColor(pixel(24, 32), 0x201008, 'MODULATEALPHA');
                expectColor(pixel(40, 32), 0x804020, 'DECAL');
                expectColor(pixel(56, 32), 0x804020, 'COPY');
            });

            test('MODULATE of a texture without alpha takes the diffuse alpha', async ({ page }) => {
                const handle = await texture(page, P.GPU_FORMAT_RGB565, 1, 1, pixels16(0xffff));
                const commands = legacy(handle).states(...blending);
                const vertices = new Commands();
                quad(vertices, FULL, { diffuse: 0x80ff0000 });
                const pixel = await draw(page, strips(commands, 0, 1), FVF_TLVERTEX, vertices, 4);
                expectColor(pixel(32, 32), 0x800000, 'red at half the diffuse alpha');
            });

            test('16 bit textures decode RGB565, ARGB1555 and ARGB4444', async ({ page }) => {
                const BACKGROUND = 0x102030;
                const formats = [
                    [P.GPU_FORMAT_RGB565, [0xf800, 0x07e0, 0x001f, 0xffff], [0xff0000, 0x00ff00, 0x0000ff, 0xffffff]],
                    // Opaque red and green, transparent blue
                    [
                        P.GPU_FORMAT_ARGB1555,
                        [0xfc00, 0x83e0, 0x001f, 0xffff],
                        [0xff0000, 0x00ff00, BACKGROUND, 0xffffff],
                    ],
                    // Opaque red, green at an alpha of 0x88, transparent blue
                    [
                        P.GPU_FORMAT_ARGB4444,
                        [0xff00, 0x80f0, 0x000f, 0xffff],
                        [0xff0000, mix(0x00ff00, BACKGROUND, 0x88 / 255), BACKGROUND, 0xffffff],
                    ],
                ] as const;
                for (const [format, texels, expected] of formats) {
                    const handle = await texture(page, format, 2, 2, pixels16(...texels));
                    const commands = new Commands()
                        .clear(0xff000000 | BACKGROUND, SIZE, SIZE)
                        .states(RS.CULLMODE, CULL.NONE, RS.ZENABLE, 0, RS.TEXTUREHANDLE, handle, ...blending);
                    commands.states(RS.TEXTUREMAPBLEND, TBLEND.MODULATE);
                    const vertices = new Commands();
                    quad(vertices, FULL);
                    const pixel = await draw(page, strips(commands, 0, 1), FVF_TLVERTEX, vertices, 4);
                    TEXELS.forEach(([x, y], i) => expectColor(pixel(x, y), expected[i], `format ${format} texel ${i}`));
                }
            });

            test('8 bit palettized textures look their texels up in the palette', async ({ page }) => {
                const source = await texture(page, P.GPU_FORMAT_P8, 2, 2, [0, 1, 2, 3]);
                // The same texels loaded into a blank texture with TEXBLT, like IDirect3DTexture2::Load does
                const loaded = await texture(page, P.GPU_FORMAT_P8, 2, 2, [0, 0, 0, 0]);
                const colors = [0xff0000, 0x00ff00, 0x0000ff, 0x804020];
                for (const handle of [source, loaded]) {
                    const commands = legacy(handle);
                    if (handle === loaded)
                        commands
                            .op(OP.TEXBLT, 1)
                            .u32(loaded)
                            .u32(source)
                            .u32(0)
                            .u32(0)
                            .u32(0)
                            .u32(0)
                            .u32(2)
                            .u32(2)
                            .u32(0);
                    // PALETTEENTRY: red, green, blue, flags
                    commands.op(OP.UPDATEPALETTE, 1).u32(handle).u16(0).u16(colors.length);
                    for (const rgb of colors) commands.u32(((rgb >> 16) & 255) | (rgb & 0xff00) | ((rgb & 255) << 16));
                    commands.op(OP.SETPALETTE, 1).u32(handle).u32(0).u32(handle);
                    const vertices = new Commands();
                    quad(vertices, FULL);
                    const pixel = await draw(page, strips(commands, 0, 1), FVF_TLVERTEX, vertices, 4);
                    TEXELS.forEach(([x, y], i) =>
                        expectColor(pixel(x, y), colors[i], `entry ${i} of texture ${handle}`),
                    );
                }
            });

            test('COLORKEYENABLE drops the texels of the source color key', async ({ page }) => {
                // Magenta is the key of the 16 bit texture, entry 0 of the palettized one
                const rgb = await texture(
                    page,
                    P.GPU_FORMAT_RGB565,
                    2,
                    2,
                    pixels16(0xf81f, 0x07e0, 0x07e0, 0xf81f),
                    0xf81f,
                );
                const p8 = await texture(page, P.GPU_FORMAT_P8, 2, 2, [0, 1, 1, 0], 0);
                const keyed = async (handle: number, enabled: number) => {
                    const commands = new Commands()
                        .clear(0xff102030, SIZE, SIZE)
                        .states(
                            RS.CULLMODE,
                            CULL.NONE,
                            RS.ZENABLE,
                            0,
                            RS.TEXTUREHANDLE,
                            handle,
                            RS.COLORKEYENABLE,
                            enabled,
                        );
                    commands.op(OP.UPDATEPALETTE, 1).u32(1).u16(0).u16(2).u32(0x00ff00ff).u32(0x0000ff00);
                    commands.op(OP.SETPALETTE, 1).u32(1).u32(0).u32(p8);
                    const vertices = new Commands();
                    quad(vertices, FULL);
                    return draw(page, strips(commands, 0, 1), FVF_TLVERTEX, vertices, 4);
                };
                for (const handle of [rgb, p8]) {
                    let pixel = await keyed(handle, 1);
                    expectColor(pixel(16, 16), 0x102030, `keyed texel of ${handle} dropped`);
                    expectColor(pixel(48, 16), 0x00ff00, `other texel of ${handle} drawn`);
                    pixel = await keyed(handle, 0);
                    expectColor(pixel(16, 16), 0xff00ff, `keyed texel of ${handle} drawn without COLORKEYENABLE`);
                }
            });

            test('without COLORKEYENABLE keyed texels stay opaque under alpha blending', async ({ page }) => {
                const handle = await texture(page, P.GPU_FORMAT_RGB565, 1, 1, pixels16(0xf81f), 0xf81f);
                const commands = legacy(handle).states(RS.COLORKEYENABLE, 0, ...blending);
                const vertices = new Commands();
                quad(vertices, FULL);
                const pixel = await draw(page, strips(commands, 0, 1), FVF_TLVERTEX, vertices, 4);
                expectColor(pixel(32, 32), 0xff00ff, 'the opaque texel of a texture without alpha');
            });

            test('keying preserves a low-alpha texel outside the key', async ({ page }) => {
                const handle = await texture(
                    page,
                    P.GPU_FORMAT_ARGB8888,
                    2,
                    1,
                    pixels32(0xffff0000, 0x4000ff00),
                    0xff0000,
                );
                const commands = legacy(handle).states(RS.COLORKEYENABLE, 1, ...blending);
                const vertices = new Commands();
                quad(vertices, FULL);
                const pixel = await draw(page, strips(commands, 0, 1), FVF_TLVERTEX, vertices, 4);
                expectColor(pixel(16, 32), 0, 'keyed red texel');
                expectColor(pixel(48, 32), 0x004000, 'non-keyed green texel blends with its original alpha');
            });

            test('keying can toggle within a batch without losing the source alpha', async ({ page }) => {
                const handle = await texture(page, P.GPU_FORMAT_ARGB8888, 1, 1, pixels32(0x80ff0000), 0xff0000);
                const commands = legacy(handle).states(RS.COLORKEYENABLE, 1, ...blending);
                strips(commands, 0, 1);
                commands.states(RS.COLORKEYENABLE, 0);
                strips(commands, 1, 1);
                const vertices = new Commands();
                quad(vertices, [0, 0, 32, SIZE]);
                quad(vertices, [32, 0, SIZE, SIZE]);
                const pixel = await draw(page, commands, FVF_TLVERTEX, vertices, 8);
                expectColor(pixel(16, 32), 0, 'keyed half');
                expectColor(pixel(48, 32), 0x800000, 'original alpha when disabled');
            });

            test('the default stages without a texture take the diffuse color and alpha', async ({ page }) => {
                // MODULATE and SELECTARG1 of a missing texture select the current color, like Wine does
                const commands = new Commands()
                    .clear(0xff000000, SIZE, SIZE)
                    .states(RS.CULLMODE, CULL.NONE, RS.ZENABLE, 0, ...blending);
                const vertices = new Commands();
                quad(vertices, FULL, { diffuse: 0x80ffffff });
                const pixel = await draw(page, strips(commands, 0, 1), FVF_TLVERTEX, vertices, 4);
                expectColor(pixel(32, 32), 0x808080, 'white at half alpha over black');
            });

            test('an RGB565 render target with its Z buffer', async ({ page }) => {
                const handle = await texture(page, P.GPU_FORMAT_RGB565, 1, 1, pixels16(0xffff));
                const commands = new Commands().op(OP.SETRENDERTARGET, 1).u32(TARGET16).u32(ZBUFFER);
                commands.clear(0xff102030, SIZE, SIZE);
                commands.states(RS.CULLMODE, CULL.NONE, RS.ZENABLE, 1, RS.TEXTUREHANDLE, handle);
                commands.states(RS.TEXTUREMAPBLEND, TBLEND.MODULATE);
                const vertices = new Commands();
                quad(vertices, [32, 0, SIZE, SIZE], { diffuse: 0xff808080 });
                const pixel = await draw(page, strips(commands, 0, 1), FVF_TLVERTEX, vertices, 4, TARGET16);
                expectColor(pixel(16, 32), 0x102030, 'the clear color', 8);
                expectColor(pixel(48, 32), 0x808080, 'the white texel times the grey diffuse color', 8);
            });

            test('the Z buffer is cleared by a DP2 CLEAR and tests LESSEQUAL', async ({ page }) => {
                const commands = new Commands().op(OP.SETRENDERTARGET, 1).u32(TARGET16).u32(ZBUFFER);
                commands.clear(0xff000000, SIZE, SIZE);
                commands.states(RS.CULLMODE, CULL.NONE, RS.TEXTUREHANDLE, 0);
                commands.states(RS.ZENABLE, 1, RS.ZWRITEENABLE, 1, RS.ZFUNC, CMP_LESSEQUAL);
                const vertices = new Commands();
                // Red in front, green behind it, blue on the right as near as red
                quad(vertices, FULL, { z: 0.5, diffuse: 0xffff0000 });
                quad(vertices, FULL, { z: 0.7, diffuse: 0xff00ff00 });
                quad(vertices, [32, 0, SIZE, SIZE], { z: 0.5, diffuse: 0xff0000ff });
                strips(commands, 0, 3);
                // A clear of only the Z buffer to 1, then white and yellow behind what was drawn, yellow as far as 1
                commands.op(OP.CLEAR, 1).u32(2).u32(0).f32(1).u32(0).u32(0).u32(0).u32(SIZE).u32(SIZE);
                quad(vertices, [0, 0, 32, 32], { z: 0.9, diffuse: 0xffffffff });
                quad(vertices, [0, 32, 32, SIZE], { z: 1, diffuse: 0xffffff00 });
                strips(commands, 3, 2);
                const pixel = await draw(page, commands, FVF_TLVERTEX, vertices, 20, TARGET16);
                expectColor(pixel(16, 16), 0xffffff, 'behind, after the Z clear');
                expectColor(pixel(48, 16), 0x0000ff, 'as near as the red');
                expectColor(pixel(16, 48), 0xffff00, 'at the depth of the clear');
                expectColor(pixel(48, 48), 0x0000ff, 'the green behind stays hidden');
            });

            test('vertex fog comes from the specular alpha', async ({ page }) => {
                const commands = legacy(0).states(RS.FOGENABLE, 1, RS.FOGCOLOR, 0x0000ff, RS.FOGTABLEMODE, FOG.NONE);
                const vertices = new Commands();
                // Fog factors of 1, half and 0, then 0 with fog off
                [0xff000000, 0x80000000, 0x00000000, 0x00000000].forEach((specular, i) => {
                    quad(vertices, [i * 16, 0, i * 16 + 16, SIZE], { diffuse: 0xffff0000, specular });
                    if (i === 3) commands.states(RS.FOGENABLE, 0);
                    strips(commands, i, 1);
                });
                const pixel = await draw(page, commands, FVF_TLVERTEX, vertices, 16);
                expectColor(pixel(8, 32), 0xff0000, 'no fog');
                expectColor(pixel(24, 32), mix(0xff0000, 0x0000ff, 0x80 / 255), 'half fog');
                expectColor(pixel(40, 32), 0x0000ff, 'all fog');
                expectColor(pixel(56, 32), 0xff0000, 'fog off');
            });

            test('table fog of pretransformed vertices goes by their Z', async ({ page }) => {
                const commands = legacy(0).states(RS.FOGENABLE, 1, RS.FOGCOLOR, 0x0000ff);
                commands.states(RS.FOGTABLEMODE, FOG.LINEAR, RS.FOGSTART, float(0.25), RS.FOGEND, float(0.75));
                const vertices = new Commands();
                // LINEAR at Z 0.1, 0.5 and 0.9, then 0.5 with a vertex fog that table fog ignores
                [0.1, 0.5, 0.9, 0.5].forEach((z, i) => {
                    const specular = i === 3 ? 0 : 0xff000000;
                    quad(vertices, [i * 16, 0, i * 16 + 16, 32], { z, diffuse: 0xffff0000, specular });
                });
                strips(commands, 0, 4);
                // EXP with a density of 2 and EXP2 with 1, at Z 0.5
                quad(vertices, [0, 32, 32, SIZE], { diffuse: 0xffff0000 });
                quad(vertices, [32, 32, SIZE, SIZE], { diffuse: 0xffff0000 });
                strips(commands.states(RS.FOGTABLEMODE, FOG.EXP, RS.FOGDENSITY, float(2)), 4, 1);
                strips(commands.states(RS.FOGTABLEMODE, FOG.EXP2, RS.FOGDENSITY, float(1)), 5, 1);
                const pixel = await draw(page, commands, FVF_TLVERTEX, vertices, 24);
                expectColor(pixel(8, 16), 0xff0000, 'LINEAR before the start');
                expectColor(pixel(24, 16), mix(0xff0000, 0x0000ff, 0.5), 'LINEAR halfway');
                expectColor(pixel(40, 16), 0x0000ff, 'LINEAR after the end');
                expectColor(pixel(56, 16), mix(0xff0000, 0x0000ff, 0.5), 'LINEAR over vertex fog');
                expectColor(pixel(16, 48), mix(0xff0000, 0x0000ff, Math.exp(-1)), 'EXP');
                expectColor(pixel(48, 48), mix(0xff0000, 0x0000ff, Math.exp(-0.25)), 'EXP2');
            });

            test('table fog goes by W when a perspective projection is set', async ({ page }) => {
                const commands = legacy(0);
                // A projection whose _34 is 1, the eye's W of pretransformed vertices is 1 / RHW
                commands.op(OP.SETTRANSFORM, 1).u32(3).f32(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0);
                commands.states(RS.FOGENABLE, 1, RS.FOGCOLOR, 0x0000ff);
                commands.states(RS.FOGTABLEMODE, FOG.LINEAR, RS.FOGSTART, float(0), RS.FOGEND, float(100));
                const vertices = new Commands();
                [20, 50, 90].forEach((w, i) =>
                    quad(vertices, [i * 16, 0, i * 16 + 16, SIZE], { rhw: 1 / w, diffuse: 0xffff0000 }),
                );
                strips(commands, 0, 3);
                quad(vertices, [48, 0, SIZE, SIZE], { rhw: 1 / 50, diffuse: 0xffff0000 });
                strips(commands.states(RS.FOGTABLEMODE, FOG.EXP, RS.FOGDENSITY, float(0.02)), 3, 1);
                const pixel = await draw(page, commands, FVF_TLVERTEX, vertices, 16);
                expectColor(pixel(8, 32), mix(0xff0000, 0x0000ff, 0.8), 'LINEAR at W 20');
                expectColor(pixel(24, 32), mix(0xff0000, 0x0000ff, 0.5), 'LINEAR at W 50');
                expectColor(pixel(40, 32), mix(0xff0000, 0x0000ff, 0.1), 'LINEAR at W 90');
                expectColor(pixel(56, 32), mix(0xff0000, 0x0000ff, Math.exp(-1)), 'EXP at W 50');
            });

            test('SPECULARENABLE adds the specular color after texturing', async ({ page }) => {
                const handle = await texture(page, P.GPU_FORMAT_ARGB8888, 1, 1, pixels32(0xffff8040));
                const commands = legacy(handle);
                const vertices = new Commands();
                for (const x of [0, 32])
                    quad(vertices, [x, 0, x + 32, SIZE], { diffuse: 0xff808080, specular: 0xff402010 });
                strips(commands.states(RS.SPECULARENABLE, 1), 0, 1);
                strips(commands.states(RS.SPECULARENABLE, 0), 1, 1);
                const pixel = await draw(page, commands, FVF_TLVERTEX, vertices, 8);
                expectColor(pixel(16, 32), 0xc06030, 'modulated texel plus specular');
                expectColor(pixel(48, 32), 0x804020, 'modulated texel');
            });

            // WebGL2 without WEBGL_provoking_vertex, like Chromium's here, rotates the first vertex last
            test('flat shading takes the colors of the first vertex', async ({ page }) => {
                const commands = legacy(0).states(RS.SHADEMODE, SHADE.FLAT, RS.SPECULARENABLE, 1);
                const vertices = new Commands();
                const v = (x: number, y: number, diffuse: number, specular: number) =>
                    vertices.f32(x, y, 0.5, 1).u32(diffuse).u32(specular).f32(0, 0);
                // A list's triangle, then a strip of two over the bottom right
                v(0, 0, 0xffff0000, 0xff000040);
                v(SIZE, 0, 0xff00ff00, 0xff004000);
                v(0, SIZE, 0xff0000ff, 0xff400000);
                v(SIZE, 0, 0xffff0000, 0);
                v(SIZE, 32, 0xff00ff00, 0);
                v(32, SIZE, 0xff0000ff, 0);
                v(SIZE, SIZE, 0xffffffff, 0);
                commands.op(OP.TRIANGLELIST, 1).u16(0).op(OP.TRIANGLESTRIP, 2).u16(3);
                const pixel = await draw(page, commands, FVF_TLVERTEX, vertices, 7);
                expectColor(pixel(10, 10), 0xff0040, 'the first vertex of the list');
                expectColor(pixel(60, 60), 0x00ff00, "the strip's second triangle starts at its second vertex");
            });
        });
    });
}
