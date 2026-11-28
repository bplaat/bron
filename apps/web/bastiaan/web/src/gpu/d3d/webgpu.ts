/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The flag values of the WebGPU specification, which aren't globals in Node

export const BufferUsage = { MAP_READ: 0x1, COPY_SRC: 0x4, COPY_DST: 0x8, INDEX: 0x10, UNIFORM: 0x40, STORAGE: 0x80 };
export const TextureUsage = { COPY_SRC: 0x1, COPY_DST: 0x2, TEXTURE_BINDING: 0x4, RENDER_ATTACHMENT: 0x10 };
export const ShaderStage = { VERTEX: 0x1, FRAGMENT: 0x2 };
export const ColorWrite = { RED: 0x1, GREEN: 0x2, BLUE: 0x4, ALPHA: 0x8, ALL: 0xf };
export const MapMode = { READ: 0x1 };

// The WebGPU device Direct3D renders with, null without WebGPU. Requested before the guest runs: the driver's
// contexts need it the moment a program creates its Direct3D device. Node passes the GPU of the webgpu package.
export async function requestDevice(gpu: GPU | undefined = globalThis.navigator?.gpu): Promise<GPUDevice | null> {
    try {
        const adapter = await gpu?.requestAdapter();
        if (!adapter) {
            console.warn(`[winxp] Direct3D: ${gpu ? 'no WebGPU adapter' : 'no WebGPU'}`);
            return null;
        }
        const bc: GPUFeatureName = 'texture-compression-bc';
        const device = await adapter.requestDevice({ requiredFeatures: adapter.features.has(bc) ? [bc] : [] });
        device.lost.then((info) => console.warn('[winxp] Direct3D: WebGPU device lost:', info.message));
        device.addEventListener('uncapturederror', (event) =>
            console.warn('[winxp] Direct3D:', (event as GPUUncapturedErrorEvent).error.message),
        );
        return device;
    } catch (error) {
        console.warn('[winxp] Direct3D: no WebGPU device:', error);
        return null;
    }
}
