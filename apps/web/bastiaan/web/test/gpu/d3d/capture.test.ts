/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Captures of Direct3D commands: a replay without the guest reads what the recording read and renders the same

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import type { Backend, Batch } from '../../../src/gpu/d3d/backends/backend.ts';
import { fromJson, record, replay, toJson } from '../../../src/gpu/d3d/capture.ts';
import { OP } from '../../../src/gpu/d3d/dp2.ts';
import { D3dHost } from '../../../src/gpu/d3d/host.ts';
import { RS } from '../../../src/gpu/d3d/state.ts';
import {
    GPU_D3D_RENDER_TARGET,
    GPU_D3D_TEXTURE,
    GPU_FORMAT_RGB565,
    GPU_FORMAT_XRGB8888,
    GPU_OP_D3D_CLEAR,
    GPU_OP_D3D_CONTEXT,
    GPU_OP_D3D_DRAW,
    V86_GPU_DONE,
} from '../../../src/gpu/protocol.ts';
import { Commands, d3dCpu, FVF, surfaceCommand } from './helpers.ts';

// A batch without its surfaces, whose ids differ between hosts
const summary = ({ passes, uniforms, vertices, indices }: Batch) => ({
    items: passes.flatMap((pass) => pass.items.map((item) => ({ ...item, textures: undefined }))),
    uniforms: Array.from(uniforms),
    vertices: Array.from(vertices),
    indices: Array.from(indices),
});

// What a backend was given: the texels it uploaded and the batches it rendered
function recordingBackend() {
    const writes: number[][] = [];
    const batches: unknown[] = [];
    const backend = {
        name: 'test',
        compressed: false,
        draws: 0,
        createTexture: (surface) => (surface.texture = {}),
        destroyTexture: () => {},
        write: (_surface, _mip, _face, data) => writes.push(Array.from(data)),
        clear: () => {},
        read: () => null,
        copy: () => {},
        presenter: () => null,
        // Like the real backends, which upload the textures the draws use
        render: (batch, surfaces) => {
            for (const pass of batch.passes)
                for (const item of pass.items)
                    if (item.type === 'draw')
                        for (const texture of item.textures) if (texture) surfaces.gpuTexture(texture);
            batches.push(summary(batch));
        },
        prune: () => {},
    } satisfies Backend;
    return { backend, writes, batches };
}

describe('Direct3D captures', () => {
    test('a replay reads what the recording read and renders the same', () => {
        const cpu = d3dCpu(1 << 16, 1 << 16);
        const host = new D3dHost(cpu);
        const recorded = recordingBackend();
        host.enable(recorded.backend);
        // A 2x2 RGB565 texture of red, green, blue and white, and a 16x16 render target
        const texture = { address: 0, pitch: 4, width: 2, height: 2 };
        cpu.devices.vga.svga_memory.set(new Uint8Array([0x00, 0xf8, 0xe0, 0x07, 0x1f, 0x00, 0xff, 0xff]));
        const target = { address: 0x1000, pitch: 64, width: 16, height: 16 };
        // A pretransformed triangle textured through the texture handle, with its vertices after the commands
        const commands = new Commands()
            .states(RS.TEXTUREHANDLE, texture.address + 1)
            .op(OP.TRIANGLELIST, 1)
            .u16(0);
        const vertices = new Commands();
        for (const [x, y, u, v] of [
            [0, 0, 0, 0],
            [16, 0, 1, 0],
            [0, 16, 0, 1],
        ])
            vertices.f32(x, y, 0.5, 1).u32(0xffffffff).u32(0).f32(u, v);
        const [commandAddress, vertexAddress] = [0x100, 0x800];
        cpu.mem8.set(commands.data, commandAddress);
        cpu.mem8.set(vertices.data, vertexAddress);

        const stop = record(host, 'triangle');
        for (const words of [
            surfaceCommand(GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, texture),
            surfaceCommand(GPU_D3D_RENDER_TARGET, GPU_FORMAT_XRGB8888, target),
            new Uint32Array([GPU_OP_D3D_CONTEXT, 1, 1, 1, target.address + 1, 0]),
            new Uint32Array([
                GPU_OP_D3D_DRAW,
                1,
                0,
                FVF.TLVERTEX,
                commandAddress,
                commands.bytes.length,
                vertexAddress,
                3,
                0,
                0,
            ]),
        ])
            assert.equal(
                host.execute(words, () => true),
                V86_GPU_DONE,
            );
        const capture = stop();
        assert.equal(capture.commands.length, 4);
        assert.ok(capture.commands[3].reads.length >= 2, 'the commands and the vertices');

        // Through JSON like the files the conformance test writes, onto a guest of its own
        const replayed = recordingBackend();
        replay(fromJson(toJson(capture)), replayed.backend);
        assert.equal(replayed.batches.length, 1);
        assert.deepEqual(replayed.batches, recorded.batches);
        assert.deepEqual(replayed.writes, recorded.writes);
        // The texels as BGRA: red, green, blue, white
        assert.deepEqual(replayed.writes[0], [0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255]);
    });

    test('a replay fails on a read the recording did not make', () => {
        const capture = {
            name: 'clear',
            vram: 4096,
            start: new D3dHost(d3dCpu()).snapshot(),
            // GPU_OP_D3D_CLEAR of one rectangle at 0x100
            commands: [{ words: [GPU_OP_D3D_CLEAR, 1, 1, 0, 0, 0, 0x100, 1], reads: [] }],
        };
        assert.throws(() => replay(capture, recordingBackend().backend), /not recorded/);
    });
});
