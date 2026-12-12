/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';
import { BACKENDS } from './backends.ts';

for (const name of BACKENDS) {
    for (const bpp of [16, 32]) {
        test(`${name} ${bpp} bpp presents without a readback until the CPU needs pixels`, async ({ page }) => {
            await page.goto('e2e/render.html');
            const result = await page.evaluate(
                async ({ name, bpp }) => {
                    const load = (path: string) => import(path);
                    const { GpuDevice }: typeof import('../src/gpu/device.ts') = await load('/src/gpu/device.ts');
                    const { setupScanout }: typeof import('../src/gpu/scanout.ts') = await load('/src/gpu/scanout.ts');
                    const { surfaceCommand }: typeof import('../test/gpu/d3d/helpers.ts') =
                        await load('/test/gpu/d3d/helpers.ts');
                    const { requestDevice, WebGpuBackend }: typeof import('../src/gpu/d3d/backends/webgpu/backend.ts') =
                        await load('/src/gpu/d3d/backends/webgpu/backend.ts');
                    const { WebGlBackend }: typeof import('../src/gpu/d3d/backends/webgl/backend.ts') = await load(
                        '/src/gpu/d3d/backends/webgl/backend.ts',
                    );
                    const p: typeof import('../src/gpu/protocol.ts') = await load('/src/gpu/protocol.ts');
                    const device = name === 'WebGPU' ? await requestDevice() : null;
                    const backend = device
                        ? new WebGpuBackend(device)
                        : name === 'WebGL2'
                          ? WebGlBackend.create()
                          : null;
                    if (!backend) return null;
                    const [width, height] = [8, 8];
                    const pitch = (width * bpp) / 8;
                    const vga = {
                        svga_memory: new Uint8Array(4096),
                        svga_width: width,
                        svga_height: height,
                        svga_bpp: bpp,
                        svga_offset: 0,
                        svga_enabled: true,
                    };
                    const command = new Uint32Array(4096 / 4);
                    const gpu = new GpuDevice({
                        devices: { vga },
                        mem8: new Uint8Array(command.buffer),
                        cr: new Int32Array(5),
                        svga_mark_dirty() {},
                    });
                    gpu.d3d.enable(backend);
                    const screen = document.body.appendChild(document.createElement('div'));
                    screen.style.cssText = 'position:relative;width:8px;height:8px';
                    screen.append(document.createElement('canvas'));
                    setupScanout(gpu, backend, screen);
                    const source = 1024;
                    const format = bpp === 16 ? p.GPU_FORMAT_RGB565 : p.GPU_FORMAT_XRGB8888;
                    const send = (words: number[] | Uint32Array) => {
                        command.set(words);
                        return gpu.execute(0, words.length * 4);
                    };
                    send(surfaceCommand(p.GPU_D3D_RENDER_TARGET, format, { address: source, pitch, width, height }));
                    const surface = [...gpu.d3d.surfaces.all][0];
                    // Red on top and blue below, both presentable before there are any valid pixels in VRAM.
                    const pixels = new Uint8Array(width * height * 4);
                    for (let i = 0; i < width * height; i++)
                        pixels.set(i < (width * height) / 2 ? [0, 0, 255, 255] : [255, 0, 0, 255], i * 4);
                    gpu.d3d.surfaces.gpuTexture(surface);
                    backend.write(surface, 0, 0, pixels, width, height);
                    surface.gpuNewer = true;
                    // Copies the next presented frame, in that frame as a WebGPU canvas is cleared after it's shown
                    const nextFrame = async () => {
                        await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
                        const canvas = screen.lastElementChild as HTMLCanvasElement;
                        const dest = document.createElement('canvas').getContext('2d')!;
                        dest.drawImage(canvas, 0, 0);
                        return (x: number, y: number) => [...dest.getImageData(x, y, 1, 1).data];
                    };
                    const blit = [
                        p.GPU_OP_D3D_PRESENT_BLT,
                        p.GPU_BLT_SOURCE,
                        p.ROP_SRCCOPY,
                        p.GPU_SURFACE_VRAM,
                        0,
                        pitch,
                        bpp,
                        width,
                        height,
                        p.GPU_SURFACE_VRAM,
                        source,
                        pitch,
                        bpp,
                        width,
                        height,
                        0,
                        0,
                        width,
                        height,
                        0,
                        0,
                        width,
                        height,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        1,
                        2,
                        0,
                        6,
                        8,
                    ];
                    const status = send(blit);
                    if (!gpu.onPresent) {
                        send([p.GPU_OP_D3D_ACCESS, source, pitch, 0, 0, height, pitch]);
                        const fence = command[p.D3D_ACCESS_FENCE];
                        while (!gpu.fence(fence)) await new Promise((resolve) => setTimeout(resolve, 5));
                        blit[0] = p.GPU_OP_BLT;
                        const fallback = send(blit);
                        return {
                            direct: false,
                            status,
                            fallback,
                            fromVram: vga.svga_memory[(3 * bpp) / 8 + (bpp === 16 ? 1 : 2)],
                            reads: gpu.readbacks,
                        };
                    }
                    const shown = await nextFrame();
                    const top = shown(3, 1);
                    const bottom = shown(3, 6);
                    const clipped = shown(0, 1);
                    const readsBeforeLock = gpu.readbacks;
                    send([p.GPU_OP_D3D_ACCESS, 0, pitch, 0, 0, height, pitch]);
                    const fence = command[p.D3D_ACCESS_FENCE];
                    while (!gpu.fence(fence)) await new Promise((resolve) => setTimeout(resolve, 5));
                    const fromVram = vga.svga_memory[(3 * bpp) / 8 + (bpp === 16 ? 1 : 2)];
                    const flip = send([p.GPU_OP_D3D_PRESENT, source]);
                    vga.svga_offset = source / (bpp / 8);
                    const flipped = (await nextFrame())(0, 6);
                    return {
                        direct: true,
                        status,
                        top,
                        bottom,
                        clipped,
                        readsBeforeLock,
                        fromVram,
                        flip,
                        flipped,
                        reads: gpu.readbacks,
                    };
                },
                { name, bpp },
            );
            if (!result) return test.skip(true, `no ${name} in this browser`);
            if (!result.direct) {
                expect(result).toEqual({
                    direct: false,
                    status: 1,
                    fallback: 0,
                    fromVram: bpp === 16 ? 0xf8 : 0xff,
                    reads: 1,
                });
                return;
            }
            expect(result).toEqual({
                direct: true,
                status: 0,
                top: [255, 0, 0, 255],
                bottom: [0, 0, 255, 255],
                clipped: [0, 0, 0, 255],
                readsBeforeLock: 0,
                fromVram: bpp === 16 ? 0xf8 : 0xff,
                flip: 0,
                flipped: [0, 0, 255, 255],
                reads: 1,
            });
        });
    }
}
