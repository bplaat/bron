/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The control words of a draw's uniforms as DirectX 6 programs set them: pretransformed vertices, fog, specular, flat
// shading, alpha test, color keys and the stages of DirectX 5 texture blending

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { decode, OP, type Sink } from '../../../src/gpu/d3d/dp2.ts';
import { F, fillUniforms, fvfInput, UNIFORM_BYTES, type StageTexture } from '../../../src/gpu/d3d/pipeline.ts';
import { CMP, FOG, RS, SHADE, State, TA, TOP, TSS } from '../../../src/gpu/d3d/state.ts';
import { CMPFUNC, Commands, FVF, TBLEND } from './helpers.ts';

// Word offsets of the uniforms the shaders' structs agree on: the misc floats, the control words and the stage words
const MISC = 324;
const MISC2 = 332;
const CONTROLS = 772;
const STAGES = 780;

const texture = (props: Partial<StageTexture> = {}): StageTexture => ({
    present: true,
    alpha: false,
    keyed: false,
    cube: false,
    rgba: false,
    ...props,
});

// The uniforms of a draw of `fvf` vertices with the state and the stages' textures
function uniforms(state: State, fvf: number, textures: StageTexture[] = []) {
    const buffer = new ArrayBuffer(UNIFORM_BYTES);
    const [f32, u32] = [new Float32Array(buffer), new Uint32Array(buffer)];
    const input = fvfInput(fvf)!;
    const target = { width: 640, height: 480, viewport: [0, 0, 640, 480] as [number, number, number, number] };
    fillUniforms(f32, u32, 0, state, input, [0], input.strides, textures, target, false, 0);
    const controls = u32[CONTROLS + 1];
    return {
        flags: u32[CONTROLS],
        alphaFunc: controls & 15,
        vertexFog: (controls >> 4) & 15,
        tableFog: (controls >> 8) & 15,
        lights: (controls >> 12) & 15,
        stages: controls >>> 24,
        // Color operation and arguments, alpha operation and arguments, texture bits
        stage: (i: number) => {
            const [color, alpha, , bits] = u32.subarray(STAGES + i * 4, STAGES + i * 4 + 4);
            const split = (word: number) => [word & 255, (word >> 8) & 255, (word >> 16) & 255];
            return { color: split(color), alpha: split(alpha), bits };
        },
        misc: [...f32.subarray(MISC, MISC + 4)],
        density: f32[MISC2],
    };
}

const has = (flags: number, flag: number) => (flags & flag) !== 0;

function withStates(...pairs: number[]) {
    const state = new State();
    for (let i = 0; i < pairs.length; i += 2) state.setRenderState(pairs[i], pairs[i + 1]);
    return state;
}

const float = (value: number) => new Uint32Array(new Float32Array([value]).buffer)[0];

// A perspective projection: _34 is 1 and _44 is 0, w is the eye space depth
const PERSPECTIVE = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 1, 0, 0, -1, 0]);

describe('Direct3D draw uniforms', () => {
    test('pretransformed vertices are neither lit nor fogged per vertex', () => {
        const state = withStates(RS.FOGENABLE, 1, RS.FOGVERTEXMODE, FOG.LINEAR, RS.SPECULARENABLE, 1);
        state.setLight(0, true, null);
        const u = uniforms(state, FVF.TLVERTEX);
        assert.ok(has(u.flags, F.TRANSFORMED));
        // LIGHTING is on by default, the runtime lit them already
        assert.ok(!has(u.flags, F.LIGHTING));
        assert.ok(!has(u.flags, F.SPECULAR_LIGHTING));
        assert.equal(u.lights, 0);
        // Fog stays on, with the fog factor the runtime put in the specular alpha
        assert.ok(has(u.flags, F.FOG));
        assert.equal(u.vertexFog, FOG.NONE);
        assert.equal(u.tableFog, FOG.NONE);
    });

    test('untransformed vertices are lit with the enabled lights and fogged per vertex', () => {
        const state = withStates(RS.FOGENABLE, 1, RS.FOGVERTEXMODE, FOG.LINEAR);
        state.setLight(0, true, null);
        state.setLight(1, false, null);
        const u = uniforms(state, FVF.VERTEX);
        assert.ok(!has(u.flags, F.TRANSFORMED));
        assert.ok(has(u.flags, F.LIGHTING));
        assert.equal(u.lights, 1);
        assert.equal(u.vertexFog, FOG.LINEAR);
        assert.equal(uniforms(withStates(RS.LIGHTING, 0), FVF.LVERTEX).flags & F.LIGHTING, 0);
    });

    test('table fog of pretransformed vertices follows FOGTABLEMODE while FOGENABLE is set', () => {
        for (const mode of [FOG.EXP, FOG.EXP2, FOG.LINEAR]) {
            const u = uniforms(withStates(RS.FOGENABLE, 1, RS.FOGTABLEMODE, mode), FVF.TLVERTEX);
            assert.ok(has(u.flags, F.FOG));
            assert.equal(u.tableFog, mode);
        }
        const off = uniforms(withStates(RS.FOGTABLEMODE, FOG.LINEAR), FVF.TLVERTEX);
        assert.ok(!has(off.flags, F.FOG));
        assert.equal(off.tableFog, FOG.NONE);
    });

    test('fog start, end and density are floats', () => {
        const state = withStates(
            RS.FOGSTART,
            float(0.25),
            RS.FOGEND,
            float(0.75),
            RS.FOGDENSITY,
            float(0.5),
            RS.ALPHAREF,
            0x80,
        );
        const u = uniforms(state, FVF.TLVERTEX);
        assert.deepEqual(u.misc.slice(1), [128, 0.25, 0.75]);
        assert.equal(u.density, 0.5);
    });

    test('perspective projections make fog depth W based, affine ones Z based', () => {
        const state = withStates(RS.FOGENABLE, 1, RS.FOGTABLEMODE, FOG.LINEAR);
        assert.ok(!has(uniforms(state, FVF.TLVERTEX).flags, F.FOG_W));
        state.setTransform(3, PERSPECTIVE);
        assert.ok(has(uniforms(state, FVF.TLVERTEX).flags, F.FOG_W));
    });

    // Drivers without transformation and lighting never see the projection, the runtime hands them its W range
    test(
        'a W range of a perspective projection makes table fog of pretransformed vertices W based',
        { todo: 'D3DDP2OP_WINFO is skipped, W fog only follows a projection set with SETTRANSFORM' },
        () => {
            const state = withStates(RS.FOGENABLE, 1, RS.FOGTABLEMODE, FOG.LINEAR);
            const sink = new Proxy({}, { get: () => () => {} }) as Sink;
            decode(new Commands().op(OP.WINFO, 1).f32(1, 1000).data, 1, 32, state, new Map(), sink, { handle: null });
            assert.ok(has(uniforms(state, FVF.TLVERTEX).flags, F.FOG_W));
        },
    );

    test('SPECULARENABLE adds the specular color, which only untransformed lit vertices compute', () => {
        const on = withStates(RS.SPECULARENABLE, 1);
        const pretransformed = uniforms(on, FVF.TLVERTEX).flags;
        assert.ok(has(pretransformed, F.SPECULAR_ADD));
        assert.ok(!has(pretransformed, F.SPECULAR_LIGHTING));
        const lit = uniforms(on, FVF.VERTEX).flags;
        assert.ok(has(lit, F.SPECULAR_ADD));
        assert.ok(has(lit, F.SPECULAR_LIGHTING));
        const off = uniforms(new State(), FVF.TLVERTEX).flags;
        assert.ok(!has(off, F.SPECULAR_ADD));
        assert.ok(!has(off, F.SPECULAR_LIGHTING));
    });

    test('only flat shading takes the colors of one vertex, Phong is Gouraud', () => {
        assert.ok(has(uniforms(withStates(RS.SHADEMODE, SHADE.FLAT), FVF.TLVERTEX).flags, F.FLAT));
        assert.ok(!has(uniforms(withStates(RS.SHADEMODE, SHADE.GOURAUD), FVF.TLVERTEX).flags, F.FLAT));
        assert.ok(!has(uniforms(withStates(RS.SHADEMODE, SHADE.PHONG), FVF.TLVERTEX).flags, F.FLAT));
    });

    test('the alpha test compares with ALPHAFUNC only while ALPHATESTENABLE is set', () => {
        assert.equal(uniforms(withStates(RS.ALPHAFUNC, CMPFUNC.GREATER), FVF.TLVERTEX).alphaFunc, CMP.ALWAYS);
        const enabled = withStates(RS.ALPHATESTENABLE, 1, RS.ALPHAFUNC, CMPFUNC.GREATER, RS.ALPHAREF, 0x40);
        const u = uniforms(enabled, FVF.TLVERTEX);
        assert.equal(u.alphaFunc, CMPFUNC.GREATER);
        assert.equal(u.misc[1], 0x40);
        // The default ALPHAFUNC is ALWAYS, so enabling the test alone lets everything through
        assert.equal(uniforms(withStates(RS.ALPHATESTENABLE, 1), FVF.TLVERTEX).alphaFunc, CMP.ALWAYS);
    });

    test('COLORKEYENABLE keys out texels only of a texture with a color key', () => {
        const keyed = [texture({ keyed: true })];
        const enabled = withStates(RS.COLORKEYENABLE, 1);
        assert.ok(has(uniforms(enabled, FVF.TLVERTEX, keyed).flags, F.COLOR_KEY));
        assert.ok(!has(uniforms(enabled, FVF.TLVERTEX, [texture()]).flags, F.COLOR_KEY));
        assert.ok(!has(uniforms(enabled, FVF.TLVERTEX).flags, F.COLOR_KEY));
        assert.ok(!has(uniforms(new State(), FVF.TLVERTEX, keyed).flags, F.COLOR_KEY));
    });

    test('without COLORKEYENABLE the keyed texels of a texture without alpha are opaque', () => {
        const opaque = (state: State, props: Partial<StageTexture>) =>
            (uniforms(state, FVF.TLVERTEX, [texture(props)]).stage(0).bits & 4) !== 0;
        assert.ok(opaque(new State(), { keyed: true }));
        assert.ok(!opaque(new State(), { keyed: true, alpha: true }));
        assert.ok(!opaque(new State(), {}));
        assert.ok(!opaque(withStates(RS.COLORKEYENABLE, 1), { keyed: true }));
    });

    test('an operation reading the texture of a stage without one selects the current color, like Wine', () => {
        const state = new State();
        state.setStageState(0, TSS.COLORARG0, TA.TEXTURE);
        state.setStageState(1, TSS.COLOROP, TOP.SELECTARG2);
        state.setStageState(1, TSS.COLORARG1, TA.TEXTURE);
        state.setStageState(1, TSS.ALPHAOP, TOP.LERP);
        state.setStageState(1, TSS.ALPHAARG0, TA.TEXTURE | TA.COMPLEMENT);
        const u = uniforms(state, FVF.TLVERTEX);
        // The default MODULATE of texture and diffuse, the alpha's SELECTARG1 of the texture
        assert.deepEqual(u.stage(0).color, [TOP.SELECTARG1, TA.CURRENT, TA.CURRENT]);
        assert.deepEqual(u.stage(0).alpha, [TOP.SELECTARG1, TA.CURRENT, TA.CURRENT]);
        // SELECTARG2 ignores the texture of its first argument, LERP reads its argument 0
        assert.deepEqual(u.stage(1).color, [TOP.SELECTARG2, TA.TEXTURE, TA.CURRENT]);
        assert.deepEqual(u.stage(1).alpha, [TOP.SELECTARG1, TA.CURRENT, TA.CURRENT]);
        // With a texture the operations stay
        assert.deepEqual(uniforms(state, FVF.TLVERTEX, [texture()]).stage(0).color, [
            TOP.MODULATE,
            TA.TEXTURE,
            TA.CURRENT,
        ]);
    });

    test('the stages run up to the first disabled color operation', () => {
        // DirectX 7's defaults: stage 0 modulates, stage 1 is disabled
        assert.equal(uniforms(new State(), FVF.TLVERTEX).stages, 1);
        const two = new State();
        two.setStageState(1, TSS.COLOROP, TOP.ADD);
        assert.equal(uniforms(two, FVF.TLVERTEX).stages, 2);
        const none = new State();
        none.setStageState(0, TSS.COLOROP, TOP.DISABLE);
        none.setStageState(1, TSS.COLOROP, TOP.ADD);
        assert.equal(uniforms(none, FVF.TLVERTEX).stages, 0);
    });

    test('a disabled alpha operation passes the alpha on', () => {
        const state = new State();
        state.setStageState(0, TSS.ALPHAOP, TOP.DISABLE);
        assert.deepEqual(uniforms(state, FVF.TLVERTEX).stage(0).alpha, [TOP.SELECTARG1, TA.CURRENT, TA.CURRENT]);
    });

    test("DirectX 5 MODULATE multiplies texture and diffuse, the alpha is the texture's only when it has one", () => {
        const state = withStates(RS.TEXTUREMAPBLEND, TBLEND.MODULATE);
        const opaque = uniforms(state, FVF.TLVERTEX, [texture()]);
        assert.equal(opaque.stages, 1);
        assert.deepEqual(opaque.stage(0).color, [TOP.MODULATE, TA.TEXTURE, TA.DIFFUSE]);
        assert.deepEqual(opaque.stage(0).alpha, [TOP.SELECTARG2, TA.TEXTURE, TA.DIFFUSE]);
        const translucent = uniforms(state, FVF.TLVERTEX, [texture({ alpha: true })]);
        assert.deepEqual(translucent.stage(0).alpha, [TOP.SELECTARG1, TA.TEXTURE, TA.DIFFUSE]);
        // Without a texture the vertex colors remain
        const untextured = uniforms(state, FVF.TLVERTEX);
        assert.deepEqual(untextured.stage(0).alpha, [TOP.SELECTARG2, TA.TEXTURE, TA.DIFFUSE]);
        assert.equal(untextured.stage(0).bits, 0);
    });

    test('DirectX 5 MODULATEALPHA multiplies the alphas whatever the texture', () => {
        const state = withStates(RS.TEXTUREMAPBLEND, TBLEND.MODULATEALPHA);
        for (const alpha of [false, true])
            assert.deepEqual(uniforms(state, FVF.TLVERTEX, [texture({ alpha })]).stage(0).alpha, [
                TOP.MODULATE,
                TA.TEXTURE,
                TA.DIFFUSE,
            ]);
    });

    test('stage operations of DirectX 6 replace the texture alpha rule of MODULATE', () => {
        const state = withStates(RS.TEXTUREMAPBLEND, TBLEND.MODULATE);
        state.setStageState(0, TSS.ALPHAOP, TOP.MODULATE);
        assert.deepEqual(uniforms(state, FVF.TLVERTEX, [texture()]).stage(0).alpha, [
            TOP.MODULATE,
            TA.TEXTURE,
            TA.DIFFUSE,
        ]);
    });

    test('the texture bits say which stages sample a texture and which sample it as RGBA', () => {
        const state = new State();
        state.setStageState(1, TSS.COLOROP, TOP.MODULATE);
        state.setStageState(2, TSS.COLOROP, TOP.MODULATE);
        const u = uniforms(state, FVF.TLVERTEX, [texture(), texture({ present: false }), texture({ rgba: true })]);
        assert.deepEqual(
            [0, 1, 2].map((i) => u.stage(i).bits),
            [1, 0, 3],
        );
    });
});
