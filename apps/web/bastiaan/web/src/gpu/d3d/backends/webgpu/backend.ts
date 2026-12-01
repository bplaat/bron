/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Direct3D on WebGPU, and the flag values of the WebGPU specification, which aren't globals in Node

import { GPU_D3D_CUBE, GPU_D3D_RENDER_TARGET } from '../../../protocol.ts';
import { dxtBlockBytes, hasStencil, isDepth } from '../../formats.ts';
import { CUBE_STAGES, UNIFORM_BYTES } from '../../pipeline.ts';
import { STAGES } from '../../state.ts';
import type { Surface, Surfaces } from '../../surfaces.ts';
import type { Backend, Batch, Clear, PipelineState, Pixels, SamplerState } from '../backend.ts';
import { CLEAR_SHADER, SHADER } from './shader.ts';

export const BufferUsage = { MAP_READ: 0x1, COPY_SRC: 0x4, COPY_DST: 0x8, INDEX: 0x10, UNIFORM: 0x40, STORAGE: 0x80 };
export const TextureUsage = { COPY_SRC: 0x1, COPY_DST: 0x2, TEXTURE_BINDING: 0x4, RENDER_ATTACHMENT: 0x10 };
export const ShaderStage = { VERTEX: 0x1, FRAGMENT: 0x2 };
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

// Direct3D on WebGPU: one shader for every draw, pipelines for the fixed function state WebGPU bakes in
export class WebGpuBackend implements Backend {
    readonly name = 'WebGPU';
    readonly compressed: boolean;
    draws = 0;
    device: GPUDevice;
    private module: GPUShaderModule;
    private clearModule: GPUShaderModule;
    private drawLayout: GPUPipelineLayout;
    private clearLayout: GPUPipelineLayout;
    private group0: GPUBindGroupLayout;
    private textureGroup: GPUBindGroupLayout;
    private clearGroup: GPUBindGroupLayout;
    private pipelines = new Map<string, GPURenderPipeline>();
    private samplers = new Map<string, GPUSampler>();
    private white: GPUTexture;
    private whiteCube: GPUTexture;
    private uniforms: GPUBuffer | null = null;
    private vertices: GPUBuffer | null = null;
    private indices: GPUBuffer | null = null;
    // Z buffers of a render target's size, Direct3D allows larger ones
    private depthTextures = new Map<Surface, GPUTexture>();

    constructor(device: GPUDevice) {
        this.device = device;
        this.compressed = device.features.has('texture-compression-bc');
        this.module = device.createShaderModule({ code: SHADER });
        this.clearModule = device.createShaderModule({ code: CLEAR_SHADER });
        this.group0 = device.createBindGroupLayout({
            entries: [
                {
                    binding: 0,
                    visibility: ShaderStage.VERTEX | ShaderStage.FRAGMENT,
                    buffer: { type: 'uniform', hasDynamicOffset: true },
                },
                { binding: 1, visibility: ShaderStage.VERTEX, buffer: { type: 'read-only-storage' } },
                { binding: 2, visibility: ShaderStage.VERTEX, buffer: { type: 'read-only-storage' } },
            ],
        });
        // A texture and sampler per stage, then the cube maps of the first stages
        this.textureGroup = device.createBindGroupLayout({
            entries: [
                ...Array.from({ length: STAGES * 2 }, (_, i): GPUBindGroupLayoutEntry =>
                    i & 1
                        ? { binding: i, visibility: ShaderStage.FRAGMENT, sampler: {} }
                        : { binding: i, visibility: ShaderStage.FRAGMENT, texture: {} },
                ),
                ...Array.from({ length: CUBE_STAGES }, (_, i): GPUBindGroupLayoutEntry => ({
                    binding: STAGES * 2 + i,
                    visibility: ShaderStage.FRAGMENT,
                    texture: { viewDimension: 'cube' },
                })),
            ],
        });
        this.clearGroup = device.createBindGroupLayout({
            entries: [
                {
                    binding: 0,
                    visibility: ShaderStage.VERTEX | ShaderStage.FRAGMENT,
                    buffer: { type: 'uniform', hasDynamicOffset: true },
                },
            ],
        });
        this.drawLayout = device.createPipelineLayout({ bindGroupLayouts: [this.group0, this.textureGroup] });
        this.clearLayout = device.createPipelineLayout({ bindGroupLayouts: [this.clearGroup] });
        this.white = device.createTexture({
            size: [1, 1],
            format: 'bgra8unorm',
            usage: TextureUsage.TEXTURE_BINDING | TextureUsage.COPY_DST,
        });
        device.queue.writeTexture({ texture: this.white }, new Uint8Array([255, 255, 255, 255]), {}, [1, 1]);
        this.whiteCube = device.createTexture({
            size: [1, 1, 6],
            format: 'bgra8unorm',
            usage: TextureUsage.TEXTURE_BINDING | TextureUsage.COPY_DST,
        });
        device.queue.writeTexture(
            { texture: this.whiteCube },
            new Uint8Array(24).fill(255),
            { bytesPerRow: 4, rowsPerImage: 1 },
            [1, 1, 6],
        );
    }

    createTexture(surface: Surface) {
        const color = !isDepth(surface.format);
        const format = surface.gpuFormat(this.compressed);
        const target = color && surface.flags & GPU_D3D_RENDER_TARGET && format === 'bgra8unorm';
        surface.texture = this.device.createTexture({
            size: [Math.max(1, surface.width), Math.max(1, surface.height), surface.faces],
            format,
            mipLevelCount: surface.mipLevels,
            usage:
                (color ? TextureUsage.TEXTURE_BINDING | TextureUsage.COPY_DST : 0) |
                (target || !color ? TextureUsage.RENDER_ATTACHMENT : 0) |
                (target ? TextureUsage.COPY_SRC : 0),
        });
    }

    destroyTexture(surface: Surface) {
        (surface.texture as GPUTexture | null)?.destroy();
    }

    write(surface: Surface, mip: number, face: number, data: Uint8Array, width: number, height: number) {
        const destination = { texture: surface.texture as GPUTexture, mipLevel: mip, origin: [0, 0, face] };
        const format = surface.gpuFormat(this.compressed);
        if (format.startsWith('bc')) {
            // Whole blocks, also for the levels smaller than one
            const [across, down] = [Math.ceil(width / 4), Math.ceil(height / 4)];
            this.device.queue.writeTexture(
                destination,
                data,
                { bytesPerRow: across * dxtBlockBytes(surface.format), rowsPerImage: down },
                [across * 4, down * 4],
            );
        } else {
            const bytes = format === 'rg8snorm' ? 2 : 4;
            this.device.queue.writeTexture(destination, data, { bytesPerRow: width * bytes }, [width, height]);
        }
    }

    clear(surface: Surface, [r, g, b, a]: number[]) {
        const encoder = this.device.createCommandEncoder();
        encoder
            .beginRenderPass({
                colorAttachments: [
                    {
                        view: (surface.texture as GPUTexture).createView(),
                        loadOp: 'clear',
                        storeOp: 'store',
                        clearValue: { r, g, b, a },
                    },
                ],
            })
            .end();
        this.device.queue.submit([encoder.finish()]);
    }

    // Copies the texture into a buffer and maps it, the map waits for the copy
    read(surface: Surface, use: (pixels: Pixels) => void) {
        const [width, height] = [surface.width, surface.height];
        const bytesPerRow = Math.ceil((width * 4) / 256) * 256;
        const buffer = this.device.createBuffer({
            size: bytesPerRow * height,
            usage: BufferUsage.COPY_DST | BufferUsage.MAP_READ,
        });
        const encoder = this.device.createCommandEncoder();
        encoder.copyTextureToBuffer({ texture: surface.texture as GPUTexture }, { buffer, bytesPerRow }, [
            width,
            height,
        ]);
        this.device.queue.submit([encoder.finish()]);
        return buffer
            .mapAsync(MapMode.READ)
            .then(() => use({ data: new Uint8Array(buffer.getMappedRange()), bytesPerRow }))
            .finally(() => buffer.destroy());
    }

    render({ passes, uniforms, vertices, indices }: Batch, surfaces: Surfaces) {
        const device = this.device;
        // The GPU copies of everything the passes use, uploaded where the CPU wrote last
        const textureViews = new Map<Surface, GPUTextureView>();
        const view = (surface: Surface) => {
            let found = textureViews.get(surface);
            if (!found) {
                const texture = surfaces.gpuTexture(surface) as GPUTexture | null;
                if (!texture) return null;
                found = texture.createView({ dimension: surface.flags & GPU_D3D_CUBE ? 'cube' : '2d' });
                textureViews.set(surface, found);
            }
            return found;
        };
        this.uniforms = this.buffer(this.uniforms, uniforms.byteLength, BufferUsage.UNIFORM);
        this.vertices = this.buffer(this.vertices, vertices.byteLength, BufferUsage.STORAGE);
        this.indices = this.buffer(this.indices, indices.byteLength, BufferUsage.INDEX | BufferUsage.STORAGE);
        device.queue.writeBuffer(this.uniforms, 0, uniforms);
        device.queue.writeBuffer(this.vertices, 0, vertices);
        device.queue.writeBuffer(this.indices, 0, indices);
        const group0 = device.createBindGroup({
            layout: this.group0,
            entries: [
                { binding: 0, resource: { buffer: this.uniforms, size: UNIFORM_BYTES } },
                { binding: 1, resource: { buffer: this.vertices } },
                { binding: 2, resource: { buffer: this.indices } },
            ],
        });
        const clearGroup = device.createBindGroup({
            layout: this.clearGroup,
            entries: [{ binding: 0, resource: { buffer: this.uniforms, size: 32 } }],
        });
        const white = this.white.createView();
        const whiteCube = this.whiteCube.createView({ dimension: 'cube' });
        const encoder = device.createCommandEncoder();
        for (const pass of passes) {
            // Attachments are one level of one layer, the top level of the first face
            const target = (surfaces.gpuTexture(pass.target) as GPUTexture | null)?.createView({
                dimension: '2d',
                mipLevelCount: 1,
                arrayLayerCount: 1,
            });
            const zbuffer = pass.zbuffer ? this.depthView(pass.zbuffer, pass.target, surfaces) : null;
            if (!target) continue;
            const render = encoder.beginRenderPass({
                colorAttachments: [{ view: target, loadOp: 'load', storeOp: 'store' }],
                depthStencilAttachment: zbuffer
                    ? {
                          view: zbuffer,
                          depthLoadOp: 'load',
                          depthStoreOp: 'store',
                          ...(hasStencil(pass.zbuffer!.format)
                              ? { stencilLoadOp: 'load', stencilStoreOp: 'store' }
                              : {}),
                      }
                    : undefined,
            });
            render.setIndexBuffer(this.indices, 'uint32');
            for (const item of pass.items) {
                if (item.type === 'clear') {
                    render.setPipeline(this.clearPipeline(item));
                    render.setBindGroup(0, clearGroup, [item.uniform * 4]);
                    render.setStencilReference(item.stencil);
                    render.setViewport(0, 0, pass.target.width, pass.target.height, 0, 1);
                    for (const [x, y, w, h] of item.rects) {
                        render.setScissorRect(x, y, w, h);
                        render.draw(3);
                    }
                    continue;
                }
                const entries: GPUBindGroupEntry[] = [];
                item.textures.forEach((texture, i) => {
                    const cube = texture !== null && (texture.flags & GPU_D3D_CUBE) !== 0;
                    entries.push({ binding: 2 * i, resource: (!cube && texture && view(texture)) || white });
                    entries.push({ binding: 2 * i + 1, resource: this.sampler(item.samplers[i]) });
                    if (i < CUBE_STAGES)
                        entries.push({
                            binding: STAGES * 2 + i,
                            resource: (cube && texture && view(texture)) || whiteCube,
                        });
                });
                render.setPipeline(this.drawPipeline(item.pipeline));
                render.setBindGroup(0, group0, [item.uniform * 4]);
                render.setBindGroup(1, device.createBindGroup({ layout: this.textureGroup, entries }));
                render.setViewport(...item.viewport);
                render.setScissorRect(...item.scissor);
                render.setStencilReference(item.stencilRef);
                // Points are quads of six vertices, the shader reads their indices itself
                if (item.pipeline.kind === 'point') render.draw(item.indexCount * 6);
                else render.drawIndexed(item.indexCount, 1, item.firstIndex);
            }
            render.end();
        }
        device.queue.submit([encoder.finish()]);
    }

    prune(alive: Set<Surface>) {
        for (const [zbuffer, texture] of this.depthTextures)
            if (!alive.has(zbuffer)) {
                texture.destroy();
                this.depthTextures.delete(zbuffer);
            }
    }

    // A buffer of at least `size` bytes, grown by doubling
    private buffer(current: GPUBuffer | null, size: number, usage: number) {
        if (current && current.size >= size) return current;
        current?.destroy();
        let grown = current ? current.size : 1 << 16;
        while (grown < size) grown *= 2;
        return this.device.createBuffer({ size: grown, usage: usage | BufferUsage.COPY_DST });
    }

    private sampler({ key, descriptor }: SamplerState) {
        let sampler = this.samplers.get(key);
        if (!sampler) this.samplers.set(key, (sampler = this.device.createSampler(descriptor)));
        return sampler;
    }

    private pipeline(key: string, create: () => GPURenderPipelineDescriptor) {
        let pipeline = this.pipelines.get(key);
        if (!pipeline) this.pipelines.set(key, (pipeline = this.device.createRenderPipeline(create())));
        return pipeline;
    }

    private drawPipeline(state: PipelineState) {
        return this.pipeline(state.key, () => ({
            layout: this.drawLayout,
            vertex: { module: this.module, entryPoint: 'vs' },
            fragment: {
                module: this.module,
                entryPoint: 'fs',
                targets: [{ format: 'bgra8unorm', blend: state.blend, writeMask: state.writeMask }],
            },
            primitive: {
                topology: state.kind === 'line' ? 'line-list' : 'triangle-list',
                cullMode: state.cullMode,
                frontFace: state.frontFace,
            },
            depthStencil: state.depthStencil,
        }));
    }

    // Clears draw a triangle over the viewport, with the scissor at each rectangle
    private clearPipeline(item: Clear) {
        return this.pipeline(item.key, () => ({
            layout: this.clearLayout,
            vertex: { module: this.clearModule, entryPoint: 'vs' },
            fragment: {
                module: this.clearModule,
                entryPoint: 'fs',
                targets: [{ format: 'bgra8unorm', writeMask: item.writeMask }],
            },
            primitive: { topology: 'triangle-list' },
            depthStencil: item.depthStencil,
        }));
    }

    // The Z buffer as an attachment of the render target's size
    private depthView(zbuffer: Surface, target: Surface, surfaces: Surfaces) {
        if (zbuffer.width === target.width && zbuffer.height === target.height)
            return (surfaces.gpuTexture(zbuffer) as GPUTexture | null)?.createView() ?? null;
        let texture = this.depthTextures.get(zbuffer);
        if (texture?.width !== target.width || texture.height !== target.height) {
            texture?.destroy();
            texture = this.device.createTexture({
                size: [target.width, target.height],
                format: zbuffer.gpuFormat(false),
                usage: TextureUsage.RENDER_ATTACHMENT,
            });
            this.depthTextures.set(zbuffer, texture);
        }
        return texture.createView();
    }
}
