/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The fixed function state: DirectX 5 texture states and blending, how stage states override them, and snapshots

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { RS, State, TA, TOP, TSS } from '../../../src/gpu/d3d/state.ts';
import { ADDRESS, FILTER, TBLEND } from './helpers.ts';

// D3DTEXTUREMAGFILTER, MINFILTER and MIPFILTER
const TFG = { POINT: 1, LINEAR: 2 };
const TFN = { POINT: 1, LINEAR: 2 };
const TFP = { NONE: 1, POINT: 2, LINEAR: 3 };

describe('Direct3D state', () => {
    test('DirectX 5 texture blending sets stage 0', () => {
        const state = new State();
        state.setRenderState(RS.TEXTUREMAPBLEND, 3); // DECALALPHA
        assert.equal(state.stage(0, TSS.COLOROP), TOP.BLENDTEXTUREALPHA);
        assert.equal(state.stage(0, TSS.ALPHAOP), TOP.SELECTARG2);
        state.setRenderState(RS.TEXTUREMIN, 6); // LINEARMIPLINEAR
        assert.deepEqual([state.stage(0, TSS.MINFILTER), state.stage(0, TSS.MIPFILTER)], [2, 3]);
    });

    test('TEXTUREHANDLE binds the texture of stage 0', () => {
        const state = new State();
        state.setRenderState(RS.TEXTUREHANDLE, 42);
        assert.equal(state.stage(0, TSS.TEXTUREMAP), 42);
        assert.equal(state.stage(1, TSS.TEXTUREMAP), 0);
        state.setRenderState(RS.TEXTUREHANDLE, 0);
        assert.equal(state.stage(0, TSS.TEXTUREMAP), 0);
    });

    test('TEXTUREADDRESS sets both directions of stage 0, TEXTUREADDRESSU and V one each', () => {
        const state = new State();
        state.setRenderState(RS.TEXTUREADDRESS, ADDRESS.CLAMP);
        assert.deepEqual([state.stage(0, TSS.ADDRESSU), state.stage(0, TSS.ADDRESSV)], [ADDRESS.CLAMP, ADDRESS.CLAMP]);
        state.setRenderState(RS.TEXTUREADDRESSU, ADDRESS.MIRROR);
        assert.deepEqual([state.stage(0, TSS.ADDRESSU), state.stage(0, TSS.ADDRESSV)], [ADDRESS.MIRROR, ADDRESS.CLAMP]);
        state.setRenderState(RS.TEXTUREADDRESSV, ADDRESS.BORDER);
        assert.deepEqual(
            [state.stage(0, TSS.ADDRESSU), state.stage(0, TSS.ADDRESSV)],
            [ADDRESS.MIRROR, ADDRESS.BORDER],
        );
        // The other stages keep their WRAP
        assert.equal(state.stage(1, TSS.ADDRESSU), ADDRESS.WRAP);
    });

    test('TEXTUREMAG of NEAREST is a point filter, of LINEAR a linear one', () => {
        const state = new State();
        state.setRenderState(RS.TEXTUREMAG, FILTER.LINEAR);
        assert.equal(state.stage(0, TSS.MAGFILTER), TFG.LINEAR);
        state.setRenderState(RS.TEXTUREMAG, FILTER.NEAREST);
        assert.equal(state.stage(0, TSS.MAGFILTER), TFG.POINT);
    });

    test('TEXTUREMIN sets the minification and mip filters of every D3DFILTER', () => {
        const state = new State();
        const filters = (filter: number) => {
            state.setRenderState(RS.TEXTUREMIN, filter);
            return [state.stage(0, TSS.MINFILTER), state.stage(0, TSS.MIPFILTER)];
        };
        // Without mipmaps, then the nearest mipmap, then between the two nearest mipmaps
        assert.deepEqual(filters(FILTER.NEAREST), [TFN.POINT, TFP.NONE]);
        assert.deepEqual(filters(FILTER.LINEAR), [TFN.LINEAR, TFP.NONE]);
        assert.deepEqual(filters(FILTER.MIPNEAREST), [TFN.POINT, TFP.POINT]);
        assert.deepEqual(filters(FILTER.MIPLINEAR), [TFN.LINEAR, TFP.POINT]);
        assert.deepEqual(filters(FILTER.LINEARMIPNEAREST), [TFN.POINT, TFP.LINEAR]);
        assert.deepEqual(filters(FILTER.LINEARMIPLINEAR), [TFN.LINEAR, TFP.LINEAR]);
    });

    test('every TEXTUREMAPBLEND becomes the stage 0 operations of its D3DTBLEND', () => {
        const state = new State();
        const blend = (value: number) => {
            state.setRenderState(RS.TEXTUREMAPBLEND, value);
            const s = (tss: number) => state.stage(0, tss);
            return {
                color: [s(TSS.COLOROP), s(TSS.COLORARG1), s(TSS.COLORARG2)],
                alpha: [s(TSS.ALPHAOP), s(TSS.ALPHAARG1), s(TSS.ALPHAARG2)],
            };
        };
        const args = (op: number) => [op, TA.TEXTURE, TA.DIFFUSE];
        // DECAL and COPY: the texture's color and alpha
        assert.deepEqual(blend(TBLEND.DECAL), { color: args(TOP.SELECTARG1), alpha: args(TOP.SELECTARG1) });
        assert.deepEqual(blend(TBLEND.COPY), { color: args(TOP.SELECTARG1), alpha: args(TOP.SELECTARG1) });
        // MODULATE: texture times diffuse, its alpha depends on the texture, see legacyModulate
        assert.deepEqual(blend(TBLEND.MODULATE).color, args(TOP.MODULATE));
        // DECALALPHA: diffuse and texture blended by the texture's alpha, the diffuse alpha
        assert.deepEqual(blend(TBLEND.DECALALPHA), {
            color: args(TOP.BLENDTEXTUREALPHA),
            alpha: args(TOP.SELECTARG2),
        });
        // MODULATEALPHA: color and alpha both multiplied
        assert.deepEqual(blend(TBLEND.MODULATEALPHA), { color: args(TOP.MODULATE), alpha: args(TOP.MODULATE) });
        // ADD: texture plus diffuse, the diffuse alpha
        assert.deepEqual(blend(TBLEND.ADD), { color: args(TOP.ADD), alpha: args(TOP.SELECTARG2) });
        // The mask modes are MODULATE and DECAL without the mask, which the HAL never offered
        assert.deepEqual(blend(TBLEND.MODULATEMASK).color, args(TOP.MODULATE));
        assert.deepEqual(blend(TBLEND.DECALMASK).color, args(TOP.SELECTARG1));
    });

    test('only MODULATE and MODULATEMASK pick their alpha by the texture', () => {
        const state = new State();
        const legacy = (value: number) => {
            state.setRenderState(RS.TEXTUREMAPBLEND, value);
            return state.legacyModulate;
        };
        assert.equal(legacy(TBLEND.MODULATE), true);
        assert.equal(legacy(TBLEND.MODULATEMASK), true);
        for (const value of [
            TBLEND.DECAL,
            TBLEND.DECALALPHA,
            TBLEND.MODULATEALPHA,
            TBLEND.DECALMASK,
            TBLEND.COPY,
            TBLEND.ADD,
        ])
            assert.equal(legacy(value), false, `D3DTBLEND ${value}`);
        assert.equal(new State().legacyModulate, false, 'DirectX 7 starts with its own stage states');
    });

    test('SetTextureStageState on stage 0 overrides the DirectX 5 texture states', () => {
        const state = new State();
        state.setRenderState(RS.TEXTUREMAPBLEND, TBLEND.MODULATE);
        state.setRenderState(RS.TEXTUREMIN, FILTER.LINEARMIPLINEAR);
        state.setRenderState(RS.TEXTUREADDRESS, ADDRESS.CLAMP);
        state.setRenderState(RS.TEXTUREHANDLE, 7);
        state.setStageState(0, TSS.MINFILTER, TFN.POINT);
        state.setStageState(0, TSS.ADDRESSU, ADDRESS.WRAP);
        state.setStageState(0, TSS.TEXTUREMAP, 9);
        assert.deepEqual(
            [state.stage(0, TSS.MINFILTER), state.stage(0, TSS.ADDRESSU), state.stage(0, TSS.TEXTUREMAP)],
            [TFN.POINT, ADDRESS.WRAP, 9],
        );
        assert.equal(state.legacyModulate, true, 'the blend stays while its operations do');
        state.setStageState(0, TSS.ALPHAOP, TOP.SELECTARG2);
        assert.equal(state.legacyModulate, false);
        assert.equal(state.stage(0, TSS.ALPHAOP), TOP.SELECTARG2);
        state.setRenderState(RS.TEXTUREMAPBLEND, TBLEND.MODULATE);
        state.setStageState(0, TSS.COLOROP, TOP.ADD);
        assert.equal(state.legacyModulate, false);
        // Other stages don't touch the blend of stage 0
        state.setRenderState(RS.TEXTUREMAPBLEND, TBLEND.MODULATE);
        state.setStageState(1, TSS.COLOROP, TOP.MODULATE);
        assert.equal(state.legacyModulate, true);
    });

    test('render state changes bump the version, so draws do not share stale uniforms', () => {
        const state = new State();
        const before = state.version;
        state.setRenderState(RS.TEXTUREMAPBLEND, TBLEND.DECAL);
        state.setStageState(0, TSS.COLOROP, TOP.MODULATE);
        assert.equal(state.version, before + 2);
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
