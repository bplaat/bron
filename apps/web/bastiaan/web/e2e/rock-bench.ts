/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Boots the disk that winxp-image/gpu-test.mjs prepares, with v86gputest.exe at logon, like the site boots its own:
// Direct3D on the browser's WebGPU or WebGL2. Checks the pictures the guest asks to be shown and puts the result in
// window.gpuTest for gpu-test.spec.ts.

import { V86 } from 'v86';
import wasmUrl from 'v86/build/v86.wasm?url';
import seabiosUrl from '../../winxp-image/bios/seabios.bin?url';
import vgabiosUrl from '../../winxp-image/bios/vgabios.bin?url';
import { requestBackend } from '../src/gpu/d3d/backends/backend.ts';
import { record, toJson, type Capture } from '../src/gpu/d3d/capture.ts';
import { GPU_FORMAT_RGB565 } from '../src/gpu/protocol.ts';
import { setupScanout } from '../src/gpu/scanout.ts';
import { GuestHost } from '../src/guest-host.ts';
import { cpu, MACHINE, patchMemoryViews, patchNetworkCard, visiblePixel } from '../src/machine.ts';
import type { GpuTest } from './gpu-test-result.ts';

// 16 bpp loses the low bits of each channel
const TOLERANCE = 8;

const params = new URLSearchParams(location.search);
const gpuTest: GpuTest = { done: null, failedChecks: [], captures: [] };
Object.assign(window, { gpuTest });

// Direct3D, which the driver's contexts need the moment a program creates its device
const backend = await requestBackend();
const emulator = new V86({
    ...MACHINE,
    wasm_path: wasmUrl,
    bios: { url: seabiosUrl },
    vga_bios: { url: vgabiosUrl },
    // Served by Vite from the file system, read in ranges as Windows reads it
    hda: { url: `/@fs${encodeURI(params.get('disk') ?? '')}`, size: Number(params.get('size')), async: true },
    screen_container: document.getElementById('screen'),
    autostart: true,
});
const host = await new Promise<GuestHost>((resolve) =>
    emulator.add_listener('emulator-loaded', () => resolve(new GuestHost(emulator))),
);
patchMemoryViews(emulator);
patchNetworkCard(emulator);
if (backend) {
    host.gpu.d3d.enable(backend);
    setupScanout(host.gpu, backend, document.getElementById('screen')!);
}
console.log(`page: Direct3D on ${backend?.name ?? 'nothing'}`);
host.setSize(1024, 768);

const vga = cpu(emulator).devices.vga;
const hex = (color: number) => color.toString(16).padStart(6, '0');
const screenChecks: Promise<void>[] = [];
let line = '';
let capturing: (() => Capture) | null = null;
let releaseReadback: (() => void) | null = null;
emulator.add_listener('serial0-output-byte', (byte) => {
    if (byte !== 10 && byte !== 13) return void (line += String.fromCharCode(byte));
    const text = line.trim();
    line = '';
    if (text.startsWith('LOG ')) console.log(`guest: ${text.slice(4)}`);
    if (text === 'HOLD-READBACK' && backend) {
        const read = backend.read;
        const gate = new Promise<void>((resolve) => {
            // Let the test report a failure if the guest blocks inside Lock.
            const timeout = setTimeout(resolve, 2000);
            releaseReadback = () => {
                clearTimeout(timeout);
                resolve();
            };
        });
        backend.read = (surface, store) => {
            backend.read = read;
            const reading = read.call(backend, surface, ({ data, bytesPerRow }) => {
                const copy = data.slice();
                void gate.then(() => store({ data: copy, bytesPerRow }));
            });
            return Promise.all([gate, reading]).then(() => {});
        };
    } else if (text === 'RELEASE-READBACK') {
        releaseReadback?.();
        releaseReadback = null;
    }
    // The Direct3D commands of a case for the replay tests, see gpu-test.mjs --capture
    if (text === 'CAPTURE END' && capturing) {
        const capture = capturing();
        gpuTest.captures.push({ name: capture.name, json: toJson(capture) });
        capturing = null;
    } else if (text.startsWith('CAPTURE ') && !capturing) {
        capturing = record(host.gpu.d3d, text.slice(8));
    }
    // The guest waits in its write, so the screen is what the guest just showed
    const check = text.match(/^CHECK-SCREEN (\d+) (\d+) ([0-9a-f]{6}) (.*)$/);
    if (check) {
        const [x, y, expected] = [Number(check[1]), Number(check[2]), parseInt(check[3], 16)];
        const name = check[4];
        const expectPixel = (shown: number) => {
            const close = [16, 8, 0].every(
                (shift) => Math.abs(((shown >> shift) & 0xff) - ((expected >> shift) & 0xff)) <= TOLERANCE,
            );
            if (close) console.log(`page: ok ${name} shows ${hex(shown)}`);
            else {
                gpuTest.failedChecks.push(name);
                console.log(`page: FAIL ${name} shows ${hex(shown)}, expected ${hex(expected)}`);
            }
        };
        const target = host.gpu.displayed;
        if (target && backend) {
            // Observe the actual GPU scanout without making the guest's VRAM current.
            const read = backend.read(target, ({ data, bytesPerRow }) => {
                const at = y * bytesPerRow + x * 4;
                let [b, g, r] = data.subarray(at, at + 3);
                if (target.format === GPU_FORMAT_RGB565) {
                    const expand = (value: number, shift: number) =>
                        ((value >> shift) << shift) | (value >> (8 - shift));
                    [r, g, b] = [expand(r, 3), expand(g, 2), expand(b, 3)];
                }
                expectPixel((r << 16) | (g << 8) | b);
            });
            if (read) screenChecks.push(read.catch(() => void gpuTest.failedChecks.push(name)));
        } else {
            expectPixel(visiblePixel(vga, x, y));
        }
    }
    const result = text.match(/^GPUTEST DONE (\d+) (\d+)$/);
    if (result) {
        const { commands, declined, presentCount } = host.gpu;
        void Promise.all(screenChecks).then(() => {
            gpuTest.done = {
                passed: Number(result[1]),
                failed: Number(result[2]),
                commands,
                declined,
                presentCount,
                directAvailable: host.gpu.onPresent !== null,
            };
        });
    }
});

Object.assign(window, { benchGpu: host.gpu, benchEmulator: emulator });
if (params.has('baseline')) host.gpu.onPresent = null;
