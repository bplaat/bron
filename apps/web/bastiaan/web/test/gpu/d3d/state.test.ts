/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The fixed function state: DirectX 5 texture blending and its snapshots

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { RS, State, TOP, TSS } from '../../../src/gpu/d3d/state.ts';

describe('Direct3D state', () => {
    test('DirectX 5 texture blending sets stage 0', () => {
        const state = new State();
        state.setRenderState(RS.TEXTUREMAPBLEND, 3); // DECALALPHA
        assert.equal(state.stage(0, TSS.COLOROP), TOP.BLENDTEXTUREALPHA);
        assert.equal(state.stage(0, TSS.ALPHAOP), TOP.SELECTARG2);
        state.setRenderState(RS.TEXTUREMIN, 6); // LINEARMIPLINEAR
        assert.deepEqual([state.stage(0, TSS.MINFILTER), state.stage(0, TSS.MIPFILTER)], [2, 3]);
    });

    test('a snapshot survives a structured clone', () => {
        const state = new State();
        state.setRenderState(RS.LIGHTING, 0);
        state.setLight(3, true, null);
        const copy = State.from(structuredClone(state.snapshot()));
        assert.equal(copy.rs[RS.LIGHTING], 0);
        assert.equal(copy.activeLights().length, 1);
        assert.equal(copy.rsFloat[RS.FOGEND], 1);
    });
});
