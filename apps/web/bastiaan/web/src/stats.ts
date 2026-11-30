/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 * SPDX-License-Identifier: MIT
 */

import type { V86 } from 'v86';
import { version as v86Version } from 'v86/package.json';
import type { GuestHost } from './guest-host.ts';
import { MACHINE } from './machine.ts';

const INTERVAL = 1000;
const GPU_COUNTERS = [
    ['commands', 'Commands'],
    ['blits', 'Blits'],
    ['texts', 'Text operations'],
    ['alphas', 'Alpha blends'],
    ['declined', 'Declined commands'],
    ['invalid', 'Invalid commands'],
    ['bytes', 'Command data'],
    ['scanlines', 'Scanline reads'],
    ['draws', 'Direct3D draws'],
    ['uploads', 'Surface uploads'],
    ['readbacks', 'Surface readbacks'],
] as const;

const number = new Intl.NumberFormat('en-US', { maximumFractionDigits: 1 });
const formatNumber = (value: number) => number.format(value);

function formatBytes(value: number) {
    const units = ['B', 'KiB', 'MiB', 'GiB'];
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
        value /= 1024;
        unit++;
    }
    return `${formatNumber(value)} ${units[unit]}`;
}

function section(container: HTMLElement, title: string, labels: readonly string[]) {
    const heading = document.createElement('h3');
    heading.textContent = title;
    const list = document.createElement('dl');
    const values = labels.map((label) => {
        const name = document.createElement('dt');
        name.textContent = label;
        const value = document.createElement('dd');
        list.append(name, value);
        return value;
    });
    container.append(heading, list);
    return (text: string[]) =>
        values.forEach((value, i) => {
            if (value.textContent !== text[i]) value.textContent = text[i];
        });
}

export function setupVmStats(emulator: V86, host: GuestHost, diskSize: number, relayEnabled: boolean) {
    const body = document.getElementById('vm-stats-body')!;
    const machine = section(body, 'Virtual machine', [
        'Emulator',
        'Status',
        'CPU',
        'CPU throughput',
        'Guest RAM',
        'Display',
        'Video RAM',
        'Guest integration',
    ]);
    const storage = section(body, 'Disk and network', [
        'Disk capacity',
        'Disk read',
        'Disk written',
        'LAN relay',
        'Received',
        'Sent',
    ]);
    const graphics = section(body, 'Graphics', ['Direct3D', ...GPU_COUNTERS.map(([, label]) => label)]);

    let read = 0;
    let written = 0;
    let received = 0;
    let sent = 0;
    emulator.add_listener('ide-read-end', ([, bytes]) => (read += bytes));
    emulator.add_listener('ide-write-end', ([, bytes]) => (written += bytes));
    emulator.add_listener('eth-receive-end', ([bytes]) => (received += bytes));
    emulator.add_listener('eth-transmit-end', ([bytes]) => (sent += bytes));

    function sample() {
        return {
            time: performance.now(),
            instructions: emulator.get_instruction_counter(),
            io: [read, written, received, sent],
            gpu: GPU_COUNTERS.map(([key]) => host.gpu[key]),
        };
    }

    let timer: number | undefined;
    let previous: ReturnType<typeof sample> | null = null;
    function render() {
        const next = sample();
        const seconds = previous ? (next.time - previous.time) / 1000 : 0;
        const running = emulator.is_running();
        // v86 exposes a wrapping 32-bit instruction counter.
        const instructions = (next.instructions - (previous?.instructions ?? next.instructions)) >>> 0;
        const throughput = seconds ? `${formatNumber(instructions / seconds / 1e6)} MIPS` : 'Sampling';
        const ratio = (total: number, last: number | undefined, bytes: boolean) => {
            const format = bytes ? formatBytes : formatNumber;
            if (!seconds || last === undefined) return format(total);
            return `${format(total)} / ${format(Math.max(0, total - last) / seconds)}/s`;
        };
        const { svga_width: width, svga_height: height, svga_bpp: bpp } = host.cpu.devices.vga;
        machine([
            `v86 ${v86Version.split('+')[0]}`,
            running ? 'Running' : 'Paused',
            'x86 / 1 vCPU',
            running ? throughput : 'Paused',
            formatBytes(MACHINE.memory_size),
            width && height && bpp ? `${width} x ${height} / ${bpp}-bit` : 'Text mode',
            formatBytes(MACHINE.vga_memory_size),
            host.agentAlive ? 'Connected' : 'Waiting',
        ]);
        const io = next.io.map((total, i) => ratio(total, previous?.io[i], true));
        storage([formatBytes(diskSize), io[0], io[1], relayEnabled ? 'Enabled' : 'Disabled', io[2], io[3]]);
        graphics([
            host.gpu.d3d.renderer ? 'WebGPU' : 'Unavailable',
            ...next.gpu.map((total, i) => ratio(total, previous?.gpu[i], GPU_COUNTERS[i][0] === 'bytes')),
        ]);
        previous = next;
    }

    document.addEventListener('visibilitychange', () => {
        previous = null;
        if (timer !== undefined && !document.hidden) render();
    });

    return {
        setVisible(visible: boolean) {
            clearInterval(timer);
            timer = undefined;
            previous = null;
            if (visible) {
                render();
                timer = window.setInterval(() => {
                    if (!document.hidden) render();
                }, INTERVAL);
            }
        },
        resample() {
            previous = null;
        },
    };
}
