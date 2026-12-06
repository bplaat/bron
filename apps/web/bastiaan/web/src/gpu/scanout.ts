/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import type { Backend } from './d3d/backends/backend.ts';
import type { Surface } from './d3d/surfaces.ts';
import type { GpuDevice } from './device.ts';

// Keep v86's canvas and input handling. A separate GPU canvas covers it while the displayed pixels live on the GPU.
export function setupScanout(gpu: GpuDevice, backend: Backend, screen: HTMLElement) {
    const vga = screen.querySelector('canvas');
    if (!vga) return;
    const canvas = document.createElement('canvas');
    canvas.setAttribute('aria-hidden', 'true');
    canvas.style.cssText = 'display:none;position:absolute;inset:0;width:100%;height:100%;pointer-events:none';
    let draw: ReturnType<Backend['presenter']>;
    try {
        draw = backend.presenter(canvas);
    } catch (error) {
        console.warn('[winxp] Direct3D presentation unavailable:', error);
        return;
    }
    if (!draw) return;
    screen.append(canvas);

    let scheduled = false;
    let last: Surface | null = null;
    let revision = -1;
    const frame = () => {
        scheduled = false;
        const surface = gpu.displayed;
        if (surface && vga.style.display !== 'none') {
            if (last !== surface || revision !== surface.gpuRevision) {
                draw(surface);
                canvas.style.display = 'block';
                last = surface;
                revision = surface.gpuRevision;
            }
            schedule();
        } else {
            canvas.style.display = 'none';
            last = null;
        }
    };
    const schedule = () => {
        if (scheduled) return;
        scheduled = true;
        requestAnimationFrame(frame);
    };
    gpu.onPresent = schedule;
}
