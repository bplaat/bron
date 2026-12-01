/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Every backend renders the same draws in the browser: render.html runs them through the Direct3D host on its WebGPU
// or WebGL2, and these tests check the pixels it reads back

import { expect, test, type Page } from '@playwright/test';
import { OP } from '../src/gpu/d3d/dp2.ts';
import { RS, TSS } from '../src/gpu/d3d/state.ts';
import { Commands } from '../test/gpu/d3d/helpers.ts';
import { SIZE, TEXTURE, type D3dPage } from './render-target.ts';

declare global {
    interface Window {
        d3d?: D3dPage;
    }
}

// The target's pixels after a draw, at x, y as 0xRRGGBB
async function draw(page: Page, commands: Commands, fvf: number, vertices: Commands, count: number) {
    const args = [commands.bytes, fvf, vertices.bytes, count] as const;
    const pixels = await page.evaluate(([c, f, v, n]) => window.d3d!.draw(c, f, v, n), args);
    return (x: number, y: number) => pixels[y * SIZE + x].toString(16).padStart(6, '0');
}

const BACKENDS = ['WebGPU', 'WebGL2'];

// Opens render.html on a backend, its name or null when the browser has none of that kind
async function open(page: Page, backend: string) {
    await page.goto(`e2e/render.html?backend=${backend}`);
    await page.waitForFunction(() => window.d3d);
    return page.evaluate(() => window.d3d!.backend);
}

// A browser without a backend would skip every case below
test('the browser has a Direct3D backend', async ({ page }) => {
    const available = [];
    for (const backend of BACKENDS) if (await open(page, backend)) available.push(backend);
    expect(available, 'WebGPU or WebGL2').not.toEqual([]);
});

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
    });
}
