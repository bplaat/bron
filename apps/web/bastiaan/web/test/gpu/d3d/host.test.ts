/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The Direct3D host without WebGPU: its saved sessions, a VM reset and malformed commands

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import type { Context } from '../../../src/gpu/d3d/context.ts';
import { D3dHost } from '../../../src/gpu/d3d/host.ts';
import {
    GPU_D3D_TEXTURE,
    GPU_FORMAT_RGB565,
    GPU_OP_D3D_CONTEXT,
    GPU_OP_D3D_DESTROY,
    GPU_OP_D3D_SURFACE,
    V86_GPU_DONE,
    V86_GPU_INVALID,
} from '../../../src/gpu/protocol.ts';
import { d3dCpu, surfaceCommand } from './helpers.ts';

const texture = surfaceCommand(GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, { address: 64, pitch: 4, width: 2, height: 2 });
const HANDLE = 65;

describe('Direct3D host', () => {
    test('a saved session restores the surfaces after a structured clone', () => {
        const cpu = d3dCpu(4096);
        const host = new D3dHost(cpu);
        assert.equal(
            host.execute(texture, () => true),
            V86_GPU_DONE,
        );
        const restored = new D3dHost(cpu);
        restored.restore(structuredClone(host.snapshot()));
        assert.equal(restored.surfaces.find(1, HANDLE)?.surface.format, GPU_FORMAT_RGB565);
    });

    test('a VM reset destroys the contexts and releases the surfaces', () => {
        const host = new D3dHost(d3dCpu(4096));
        host.execute(texture, () => true);
        let destroyed = 0;
        host.contexts.set(1, { destroy: () => destroyed++ } as unknown as Context);
        host.reset();
        assert.equal(destroyed, 1);
        assert.equal(host.contexts.size, 0);
        assert.equal(host.surfaces.find(1, HANDLE), undefined);
        assert.deepEqual(host.snapshot(), { surfaces: { surfaces: [], palettes: new Map() }, contexts: [] });
    });

    test('commands shorter than their op needs are invalid', () => {
        const host = new D3dHost(d3dCpu(4096));
        for (const op of [GPU_OP_D3D_SURFACE, GPU_OP_D3D_DESTROY, GPU_OP_D3D_CONTEXT])
            assert.equal(
                host.execute(new Uint32Array([op]), () => true),
                V86_GPU_INVALID,
            );
    });
});
