/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The Direct3D commands of the display driver: surfaces, contexts and their DrawPrimitives2 buffers, which the page
// reads from the calling process's memory. Without WebGPU contexts fail to create, so Direct3D says there is no
// device while the surfaces and DirectDraw keep working.

import { readLinear, writeLinear } from '../../guest-memory.ts';
import {
    D3D_ACCESS_FENCE,
    D3D_ACCESS_WORDS,
    D3D_CLEAR_WORDS,
    D3D_DRAW_ERROR,
    D3D_DRAW_WORDS,
    GPU_OP_D3D_ACCESS,
    GPU_OP_D3D_CLEAR,
    GPU_OP_D3D_COLOR_KEY,
    GPU_OP_D3D_CONTEXT,
    GPU_OP_D3D_CONTEXT_DESTROY,
    GPU_OP_D3D_DESTROY,
    GPU_OP_D3D_DRAW,
    GPU_OP_D3D_SURFACE,
    V86_GPU_DONE,
    V86_GPU_INVALID,
    V86_GPU_PUNT,
} from '../protocol.ts';
import { Context, Renderer } from './context.ts';
import { Dp2Error } from './dp2.ts';
import { RENDER_STATES } from './state.ts';
import { Surfaces, type D3dCpu } from './surfaces.ts';

const MAX_RECTS = 4096;
// The largest command buffer of a DrawPrimitives2 call
const MAX_COMMAND_BYTES = 1 << 24;

export class D3dHost {
    cpu: D3dCpu;
    surfaces: Surfaces;
    renderer: Renderer | null = null;
    contexts = new Map<number, Context>();

    constructor(cpu: D3dCpu) {
        this.cpu = cpu;
        this.surfaces = new Surfaces(cpu);
    }

    // Direct3D on a WebGPU device, which the page asked for before the guest needs it
    enable(device: GPUDevice) {
        this.renderer = new Renderer(device);
        this.surfaces.device = device;
    }

    reset() {
        for (const context of this.contexts.values()) context.destroy();
        this.contexts.clear();
        this.surfaces.clear();
    }

    // What a saved session keeps of the guest's Direct3D next to the machine's state
    snapshot() {
        return {
            surfaces: this.surfaces.snapshot(),
            contexts: [...this.contexts.values()].map((context) => context.snapshot()),
        };
    }

    restore(snapshot: unknown) {
        const saved = snapshot as ReturnType<D3dHost['snapshot']>;
        if (!saved?.surfaces) return;
        this.surfaces.restore(saved.surfaces);
        // Contexts need WebGPU, without it their programs get errors like a lost device
        if (!this.renderer) return;
        for (const context of saved.contexts)
            this.contexts.set(context.id, Context.from(context, this.renderer, this.surfaces));
    }

    get draws() {
        return this.renderer?.draws ?? 0;
    }

    // One command; `write` stores a result word of the command in guest memory
    execute(words: Uint32Array, write: (index: number, value: number) => boolean) {
        const op = words[0];
        if (op === GPU_OP_D3D_SURFACE) return this.surfaces.register(words) ? V86_GPU_DONE : V86_GPU_INVALID;
        if (op === GPU_OP_D3D_DESTROY) {
            if (words.length < 4) return V86_GPU_INVALID;
            this.surfaces.destroy(words[1], words[2], words[3]);
            for (const context of this.contexts.values()) context.prune();
            return V86_GPU_DONE;
        }
        if (op === GPU_OP_D3D_COLOR_KEY) {
            if (words.length < 4) return V86_GPU_INVALID;
            this.surfaces.colorKey(words[1], words[2] ? words[3] : null);
            return V86_GPU_DONE;
        }
        if (op === GPU_OP_D3D_ACCESS) {
            if (words.length < D3D_ACCESS_WORDS) return V86_GPU_INVALID;
            const [, address, rowBytes, writes, , rows, pitch] = words;
            write(D3D_ACCESS_FENCE, this.surfaces.access({ address, rowBytes, rows, pitch }, writes !== 0));
            return [...this.surfaces.all].some((surface) => surface.vram) ? V86_GPU_DONE : V86_GPU_PUNT;
        }
        if (op === GPU_OP_D3D_CONTEXT) {
            if (words.length < 6) return V86_GPU_INVALID;
            if (!this.renderer) return V86_GPU_PUNT;
            const [, id, local, pid, target, zbuffer] = words;
            this.contexts.get(id)?.destroy();
            const context = new Context(id, local, pid, this.renderer, this.surfaces);
            context.target = target;
            context.zbuffer = zbuffer;
            this.contexts.set(id, context);
            return V86_GPU_DONE;
        }
        if (op === GPU_OP_D3D_CONTEXT_DESTROY) {
            if (words.length < 3) return V86_GPU_INVALID;
            for (const [id, context] of this.contexts) {
                if (words[1] ? id === words[1] : context.pid === words[2]) {
                    context.destroy();
                    this.contexts.delete(id);
                }
            }
            return V86_GPU_DONE;
        }
        if (op === GPU_OP_D3D_DRAW) return this.draw(words, write);
        if (op === GPU_OP_D3D_CLEAR) {
            if (words.length < D3D_CLEAR_WORDS) return V86_GPU_INVALID;
            const context = this.contexts.get(words[1]);
            const [address, count] = [words[6], Math.min(words[7], MAX_RECTS)];
            const bytes = count ? readLinear(this.cpu, address, count * 16) : new Uint8Array(0);
            if (!context || !bytes) return V86_GPU_INVALID;
            const rects = new Int32Array(bytes.buffer);
            const depth = new Float32Array(words.buffer, words.byteOffset + 16, 1)[0];
            context.clear(
                words[2],
                words[3],
                depth,
                words[5],
                Array.from({ length: count }, (_, i) => ({
                    left: rects[i * 4],
                    top: rects[i * 4 + 1],
                    right: rects[i * 4 + 2],
                    bottom: rects[i * 4 + 3],
                })),
            );
            context.flush();
            return V86_GPU_DONE;
        }
        return V86_GPU_INVALID;
    }

    private draw(words: Uint32Array, write: (index: number, value: number) => boolean) {
        if (words.length < D3D_DRAW_WORDS) return V86_GPU_INVALID;
        const [, id, , fvf, commandAddress, commandLength, vertexAddress, , statesAddress] = words;
        const context = this.contexts.get(id);
        const commands =
            commandLength <= MAX_COMMAND_BYTES ? readLinear(this.cpu, commandAddress, commandLength) : null;
        if (!context || !commands) {
            write(D3D_DRAW_ERROR, 0);
            return V86_GPU_INVALID;
        }
        // The runtime reads its render states back from the array the driver keeps up to date
        const writeBack = (renderStates: [number, number][]) => {
            if (statesAddress)
                for (const [state, value] of renderStates)
                    if (state < RENDER_STATES)
                        writeLinear(
                            this.cpu,
                            statesAddress + state * 4,
                            new Uint8Array(new Uint32Array([value]).buffer),
                        );
        };
        try {
            // The vertices the primitives use, the runtime's vertex count doesn't always cover what its indices reach
            const load = (offset: number, length: number) =>
                vertexAddress ? readLinear(this.cpu, vertexAddress + offset, length) : null;
            writeBack(context.execute(commands, commandAddress, fvf, load).renderStates);
            return V86_GPU_DONE;
        } catch (error) {
            if (!(error instanceof Dp2Error)) throw error;
            console.debug('[winxp] DrawPrimitives2:', error.message);
            writeBack(error.renderStates);
            write(D3D_DRAW_ERROR, error.offset);
            return V86_GPU_INVALID;
        }
    }
}
