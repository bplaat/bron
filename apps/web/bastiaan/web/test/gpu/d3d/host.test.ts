/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The Direct3D host without WebGPU: its saved sessions

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { D3dHost } from '../../../src/gpu/d3d/host.ts';
import { GPU_D3D_TEXTURE, GPU_FORMAT_RGB565, V86_GPU_DONE } from '../../../src/gpu/protocol.ts';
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
});
