/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The vertex inputs of FVFs and DirectX 8 declarations

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { declarationInput, E, fvfInput, T } from '../../../src/gpu/d3d/pipeline.ts';
import { FVF } from './helpers.ts';

describe('Direct3D vertex inputs', () => {
    test('FVFs become elements of stream 0', () => {
        // D3DLVERTEX: XYZ, the reserved dword, diffuse, specular, one texture coordinate set
        const lvertex = fvfInput(0x2 | 0x20 | 0x40 | 0x80 | 0x100)!;
        assert.deepEqual(lvertex.elements[E.POSITION], { stream: 0, offset: 0, type: T.FLOAT3 });
        assert.equal(lvertex.elements[E.PSIZE], null);
        assert.deepEqual(lvertex.elements[E.DIFFUSE], { stream: 0, offset: 16, type: T.D3DCOLOR });
        assert.deepEqual(lvertex.elements[E.TEXCOORD0], { stream: 0, offset: 24, type: T.FLOAT2 });
        assert.equal(lvertex.strides[0], 32);
        // DirectX 8 reads the same bit as the point size
        assert.deepEqual(fvfInput(0x2 | 0x20, true)!.elements[E.PSIZE], { stream: 0, offset: 12, type: T.FLOAT1 });
        // XYZB1 has one blend weight, XYZRHW is pretransformed, texture coordinate sizes come from the high bits
        assert.deepEqual(fvfInput(0x6)!.elements[E.BLENDWEIGHT], { stream: 0, offset: 12, type: T.FLOAT1 });
        assert.equal(fvfInput(0x4)!.transformed, true);
        assert.deepEqual(fvfInput(0x2 | 0x100 | (1 << 16))!.elements[E.TEXCOORD0]?.type, T.FLOAT3);
        // XYZB2 with D3DFVF_LASTBETA_UBYTE4: one weight, then the matrix indices
        const indexed = fvfInput(0x8 | 0x1000 | 0x10)!;
        assert.deepEqual(indexed.elements[E.BLENDWEIGHT], { stream: 0, offset: 12, type: T.FLOAT1 });
        assert.deepEqual(indexed.elements[E.NORMAL], { stream: 0, offset: 20, type: T.FLOAT3 });
    });

    test('D3DVERTEX has a position, a normal and one texture coordinate set, untransformed', () => {
        const vertex = fvfInput(FVF.VERTEX)!;
        assert.equal(vertex.transformed, false);
        assert.deepEqual(vertex.elements[E.POSITION], { stream: 0, offset: 0, type: T.FLOAT3 });
        assert.deepEqual(vertex.elements[E.NORMAL], { stream: 0, offset: 12, type: T.FLOAT3 });
        assert.deepEqual(vertex.elements[E.TEXCOORD0], { stream: 0, offset: 24, type: T.FLOAT2 });
        assert.equal(vertex.elements[E.DIFFUSE], null);
        assert.equal(vertex.elements[E.SPECULAR], null);
        assert.equal(vertex.elements[E.TEXCOORD0 + 1], null);
        assert.equal(vertex.strides[0], 32);
    });

    test('D3DLVERTEX skips its reserved dword before the diffuse and specular colors', () => {
        const lvertex = fvfInput(FVF.LVERTEX)!;
        assert.equal(lvertex.transformed, false);
        assert.deepEqual(lvertex.elements[E.POSITION], { stream: 0, offset: 0, type: T.FLOAT3 });
        assert.equal(lvertex.elements[E.NORMAL], null);
        assert.equal(lvertex.elements[E.PSIZE], null);
        assert.deepEqual(lvertex.elements[E.DIFFUSE], { stream: 0, offset: 16, type: T.D3DCOLOR });
        assert.deepEqual(lvertex.elements[E.SPECULAR], { stream: 0, offset: 20, type: T.D3DCOLOR });
        assert.deepEqual(lvertex.elements[E.TEXCOORD0], { stream: 0, offset: 24, type: T.FLOAT2 });
        assert.equal(lvertex.strides[0], 32);
    });

    test('D3DTLVERTEX is pretransformed with x, y, z and rhw, then its colors and coordinates', () => {
        const tlvertex = fvfInput(FVF.TLVERTEX)!;
        assert.equal(tlvertex.transformed, true);
        assert.deepEqual(tlvertex.elements[E.POSITION], { stream: 0, offset: 0, type: T.FLOAT4 });
        assert.equal(tlvertex.elements[E.NORMAL], null);
        assert.deepEqual(tlvertex.elements[E.DIFFUSE], { stream: 0, offset: 16, type: T.D3DCOLOR });
        assert.deepEqual(tlvertex.elements[E.SPECULAR], { stream: 0, offset: 20, type: T.D3DCOLOR });
        assert.deepEqual(tlvertex.elements[E.TEXCOORD0], { stream: 0, offset: 24, type: T.FLOAT2 });
        assert.deepEqual(tlvertex.strides, [32, 0, 0, 0, 0, 0, 0, 0]);
        // Only stream 0 has vertices
        assert.ok(tlvertex.elements.every((element) => element === null || element.stream === 0));
    });

    test('an FVF without a position has no vertex input', () => {
        assert.equal(fvfInput(0), null);
        assert.equal(fvfInput(0x40 | 0x100), null);
    });

    test('declarations spread elements over streams', () => {
        const stream = (n: number) => (1 << 29) | n;
        const reg = (register: number, type: number) => (2 << 29) | (type << 16) | register;
        const skip = (dwords: number) => (2 << 29) | 0x10000000 | (dwords << 16);
        const input = declarationInput(
            new Uint32Array([
                stream(0),
                reg(E.POSITION, T.FLOAT3),
                skip(1),
                reg(E.NORMAL, T.FLOAT3),
                stream(1),
                reg(E.DIFFUSE, T.D3DCOLOR),
                0xffffffff,
            ]),
        )!;
        assert.deepEqual(input.elements[E.NORMAL], { stream: 0, offset: 16, type: T.FLOAT3 });
        assert.deepEqual(input.elements[E.DIFFUSE], { stream: 1, offset: 0, type: T.D3DCOLOR });
        assert.deepEqual(input.strides.slice(0, 2), [28, 4]);
        // Tessellator streams are for patches, which the caps don't claim
        assert.equal(declarationInput(new Uint32Array([(1 << 29) | 0x10000000])), null);
        // Constants carry their data, which isn't tokens
        const constants = (4 << 29) | (1 << 25);
        const withConstants = declarationInput(
            new Uint32Array([stream(0), constants, ...new Array(4).fill(0xffffffff), reg(E.POSITION, T.FLOAT3)]),
        )!;
        assert.deepEqual(withConstants.elements[E.POSITION], { stream: 0, offset: 0, type: T.FLOAT3 });
    });
});
