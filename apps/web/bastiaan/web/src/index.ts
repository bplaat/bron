/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { V86, type V86Options } from 'v86';
import wasmUrl from 'v86/build/v86.wasm?url';
import { createBackup, readBackup } from './backup.ts';
import { requestBackend } from './gpu/d3d/backends/backend.ts';
import { WebGpuBackend } from './gpu/d3d/backends/webgpu/backend.ts';
import type { Surfaces } from './gpu/d3d/surfaces.ts';
import { setupScanout } from './gpu/scanout.ts';
import { GuestHost, type Clipboard, type Image } from './guest-host.ts';
import { cpu, DISK_CHUNK_SIZE, MACHINE, patchMemoryViews, patchNetworkCard } from './machine.ts';
import { setupVmMenu } from './menu.ts';
import { saveVmState, SessionStore } from './persist.ts';
import { setupVmStats } from './stats.ts';
import './index.css';

const BASE = 'winxp/';
const MIN_SIZE = [800, 600]; // smaller makes Windows offer to fix the resolution, the page scales down instead
const MAX_SIZE = [2560, 1600];
const MAX_DROP_BYTES = 256 * 1024 * 1024; // dropped files are kept in browser memory
const IS_MAC = /Mac|iPhone|iPad/.test(navigator.platform);
const SAVE_INTERVAL = 2 * 60 * 1000;
// LAN with the other visitors through the server's relay next to the page, or VITE_RELAY_URL ('' turns it off)
const RELAY_URL = import.meta.env.VITE_RELAY_URL ?? new URL('relay', location.href).href.replace(/^http/, 'ws');
const BEST_EFFORT = 'Sessions are kept in this browser on a best effort basis, without guarantees.';

const element = (id: string) => document.getElementById(id) as HTMLElement;
const screen = element('screen');
const boot = element('boot');
const bootStatus = element('boot-status');
const drop = element('drop');
const balloon = element('balloon');
const activity = element('activity');

// Notification balloon, optionally doing something when clicked
interface NotifyOptions {
    sticky?: boolean;
    url?: string | null;
    onClick?: (() => void) | null;
}

let balloonTimer: number | undefined;
let balloonAction: (() => void) | null = null;
function notify(title: string, text: string, { sticky = false, url = null, onClick = null }: NotifyOptions = {}) {
    element('balloon-title').textContent = title;
    element('balloon-text').textContent = text;
    balloonAction = url ? () => openTab(url) : onClick;
    balloon.classList.toggle('is-link', !!balloonAction);
    balloon.classList.add('is-visible');
    clearTimeout(balloonTimer);
    const duration = balloonAction || text.length > 100 ? 8000 : 4000;
    if (!sticky) balloonTimer = setTimeout(() => balloon.classList.remove('is-visible'), duration);
}
// Returns false when the browser blocked the new tab
function openTab(url: string) {
    const tab = window.open(url, '_blank');
    if (tab) tab.opener = null;
    return !!tab;
}

balloon.addEventListener('click', () => {
    balloonAction?.();
    balloon.classList.remove('is-visible');
});

function formatBytes(bytes: number) {
    return bytes < 1024 * 1024 ? `${Math.ceil(bytes / 1024)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

// Emulator, resuming the session saved in this browser when there is one
const disk: { size: number; build: string } = await fetch(BASE + 'disk.json').then((response) => response.json());
const sessions = await SessionStore.open(disk.build).catch(() => null);
const session = await sessions?.load().catch(() => null);
// MAC address translation is missing from v86's types
const options: V86Options & { mac_address_translation: boolean } = {
    ...MACHINE,
    wasm_path: wasmUrl,
    bios: { url: BASE + 'seabios.bin' },
    vga_bios: { url: BASE + 'vgabios.bin' },
    // C: streams in compressed chunks as Windows reads it
    hda: {
        url: BASE + 'disk/c.img.zst',
        size: disk.size,
        async: true,
        fixed_chunk_size: DISK_CHUNK_SIZE,
        use_parts: true,
    },
    initial_state: session ? { buffer: session.state } : { url: BASE + 'state.bin.zst' },
    net_device: RELAY_URL ? { ...MACHINE.net_device, relay_url: RELAY_URL } : MACHINE.net_device,
    mac_address_translation: true, // every visitor resumes the same snapshot, v86 gives each page its own MAC
    screen_container: screen,
    autostart: !session, // the saved disk blocks go back in first
};
const emulator = new V86(options);

let activityTimer: number | undefined;
emulator.add_listener('download-progress', (event) => {
    if (event.file_name.includes('/disk/')) {
        // Show the disk light while chunks stream in
        activity.classList.add('is-visible');
        clearTimeout(activityTimer);
        activityTimer = setTimeout(() => activity.classList.remove('is-visible'), 300);
    }
});
emulator.add_listener('download-error', () => {
    bootStatus.textContent = 'Windows XP could not be loaded, please reload the page.';
});

const host = await new Promise<GuestHost>((resolve) =>
    emulator.add_listener('emulator-loaded', () => resolve(new GuestHost(emulator))),
);
patchMemoryViews(emulator);
patchNetworkCard(emulator);
// Direct3D, while the snapshot loads; without WebGPU or WebGL2 programs find no Direct3D device
const gpuBackend = requestBackend().then((backend) => {
    if (backend) {
        host.gpu.d3d.enable(backend);
        setupScanout(host.gpu, backend, screen);
    }
    if (backend instanceof WebGpuBackend && !backend.device.adapterInfo?.isFallbackAdapter)
        presentWhileReading(backend.device, host.gpu.d3d.surfaces);
    return backend;
});

// Firefox delivers mapped buffers only when it polls its GPU devices, 100 ms apart, which every Present's readback
// would wait for. Presenting a WebGPU canvas makes it poll too: a hidden one is presented each frame while readbacks
// are under way.
function presentWhileReading(device: GPUDevice, surfaces: Surfaces) {
    const canvas = Object.assign(document.createElement('canvas'), { width: 1, height: 1 });
    canvas.setAttribute('aria-hidden', 'true');
    canvas.style.cssText = 'position:fixed;right:0;bottom:0;width:1px;height:1px;opacity:0.01;pointer-events:none';
    document.body.append(canvas);
    const context = canvas.getContext('webgpu') as GPUCanvasContext | null;
    if (!context) return;
    context.configure({ device, format: navigator.gpu.getPreferredCanvasFormat(), alphaMode: 'premultiplied' });
    let running = false;
    const frame = () => {
        running = surfaces.reading;
        if (!running) return;
        const encoder = device.createCommandEncoder();
        encoder
            .beginRenderPass({
                colorAttachments: [
                    { view: context.getCurrentTexture().createView(), loadOp: 'clear', storeOp: 'store' },
                ],
            })
            .end();
        device.queue.submit([encoder.finish()]);
        requestAnimationFrame(frame);
    };
    surfaces.onReadback = () => {
        if (!running) {
            running = true;
            requestAnimationFrame(frame);
        }
    };
}

// Session: saved when the page is hidden and every few minutes, a click on the notice starts over
const hda = cpu(emulator).devices.ide.primary.master.buffer;
const stats = setupVmStats(emulator, host, disk.size, !!RELAY_URL);
let sessionBusy = false;
let pendingSave: Promise<void> | undefined;
const backupFile = document.querySelector<HTMLInputElement>('#vm-backup-file')!;

async function captureGraphics() {
    await host.gpu.d3d.surfaces.settle();
    return host.gpu.d3d.snapshot();
}

// Back to the snapshot every visit starts from: the saved session goes and the page resumes the snapshot again
async function resetMachine() {
    if (sessionBusy) return;
    const consequences =
        "Windows XP will go back to its original state. This will permanently remove your files and changes from this browser's virtual hard disk.";
    if (!window.confirm(`Reset virtual machine?\n\n${consequences}`)) return;
    sessionBusy = true;
    await pendingSave;
    const running = emulator.is_running();
    try {
        await emulator.stop();
        await sessions?.clear();
        location.reload();
    } catch (error) {
        if (running) await emulator.run();
        sessionBusy = false;
        console.warn('Could not reset the virtual machine', error);
        notify('Reset failed', 'Your session is still open. Please try again.');
    }
}

async function downloadBackup() {
    if (sessionBusy) return;
    sessionBusy = true;
    notify('Preparing VM backup', 'Saving the machine state and hard disk changes.', { sticky: true });
    try {
        await pendingSave;
        const running = emulator.is_running();
        let graphics: unknown;
        let state: ArrayBuffer;
        try {
            await emulator.stop();
            graphics = await captureGraphics();
            state = await saveVmState(emulator, hda, true);
        } finally {
            if (running) await emulator.run();
        }
        const backup = await createBackup(disk.build, state, graphics);
        const url = URL.createObjectURL(backup);
        const date = new Date().toISOString().slice(0, 19).replaceAll(':', '-');
        const filename = `windows-xp-${date}.winxp`;
        const download = () => {
            const link = Object.assign(document.createElement('a'), { href: url, download: filename });
            document.body.append(link);
            link.click();
            link.remove();
        };
        download();
        setTimeout(() => URL.revokeObjectURL(url), 60_000);
        notify('VM backup ready', 'Click here if the .winxp download did not start.', { onClick: download });
    } catch (error) {
        console.warn('Could not export the VM backup', error);
        notify('Download failed', 'The VM backup could not be created. Please try again.');
    } finally {
        sessionBusy = false;
    }
}

function chooseBackup() {
    if (sessionBusy) return;
    if (sessions) backupFile.click();
    else notify('Load unavailable', 'Allow browser storage to load a VM backup.');
}

backupFile.addEventListener('change', async () => {
    const file = backupFile.files?.[0];
    backupFile.value = '';
    if (!file || !sessions || sessionBusy) return;
    sessionBusy = true;
    let reloading = false;
    notify('Checking VM backup', file.name, { sticky: true });
    try {
        const backup = await readBackup(file, disk.build);
        if (!window.confirm('Load VM backup?\n\nThis will replace the current machine state and hard disk changes.')) {
            balloon.classList.remove('is-visible');
            return;
        }
        await pendingSave;
        await sessions.replace(backup);
        location.reload();
        reloading = true;
    } catch (error) {
        console.warn('Could not load the VM backup', error);
        notify('Load failed', error instanceof Error ? error.message : 'The backup could not be loaded.');
    } finally {
        if (!reloading) sessionBusy = false;
    }
});

if (sessions && session) {
    sessions.restore(hda, session.chunks);
    // The Direct3D contexts of the session need the backend again
    if (session.gpu) {
        await gpuBackend;
        host.gpu.d3d.restore(session.gpu);
    }
    emulator.run();
    notify('Welcome back', `Your previous session was restored. ${BEST_EFFORT} Click here to start fresh.`, {
        onClick: resetMachine,
    });
} else if (sessions?.outdated) {
    notify(
        'Windows was updated',
        `The disk changed since your last visit, so your previous session could not be restored. ${BEST_EFFORT}`,
    );
}
// The snapshot's address belongs to everyone who resumed it
if (RELAY_URL) host.renewNetwork();
if (sessions) {
    sessions.track(hda, DISK_CHUNK_SIZE);
    const save = () => {
        if (sessionBusy || pendingSave) return;
        pendingSave = sessions
            .save(emulator, captureGraphics)
            .catch((error) => console.warn('Could not save the session', error))
            .finally(() => (pendingSave = undefined));
    };
    document.addEventListener('visibilitychange', () => document.visibilityState === 'hidden' && save());
    setInterval(() => document.visibilityState === 'visible' && save(), SAVE_INTERVAL);
}
setupVmMenu({ reset: resetMachine, download: downloadBackup, load: chooseBackup }, stats.setVisible);

// Follow the window size: the guest switches to it, smaller windows scale the guest down
function guestSize(): [number, number] {
    // v86 undoes fractional device pixel ratios, so ask for device pixels there
    const ratio = window.devicePixelRatio % 1 ? window.devicePixelRatio : 1;
    return [
        Math.min(MAX_SIZE[0], Math.max(MIN_SIZE[0], Math.floor(window.innerWidth * ratio))),
        Math.min(MAX_SIZE[1], Math.max(MIN_SIZE[1], Math.floor(window.innerHeight * ratio))),
    ];
}

function fitScreen() {
    const { offsetWidth: width, offsetHeight: height } = screen;
    const scale = width && height ? Math.min(1, window.innerWidth / width, window.innerHeight / height) : 1;
    screen.style.setProperty('--scale', String(scale));
}

let resizeTimer: number | undefined;
function resize() {
    fitScreen();
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => host.setSize(...guestSize()), 250);
}
host.setSize(...guestSize());
window.addEventListener('resize', resize);
new ResizeObserver(fitScreen).observe(screen);

// Reveal the desktop once it runs at the window size and Windows had a moment to repaint, or after a while regardless
const REVEAL_SETTLE = 800;
const REVEAL_TIMEOUT = 8000;
const revealStart = performance.now();
let revealSized: number | null = null;
const reveal = setInterval(() => {
    const [width, height] = guestSize();
    const vga = cpu(emulator).devices.vga;
    const sized = vga.svga_width === width && vga.svga_height === height;
    revealSized = sized ? (revealSized ?? performance.now()) : null;
    const now = performance.now();
    if ((revealSized && now - revealSized > REVEAL_SETTLE) || now - revealStart > REVEAL_TIMEOUT) {
        clearInterval(reveal);
        boot.classList.add('is-hidden');
        setTimeout(() => boot.remove(), 600);
    }
}, 100);

// Links opened in Windows open in a new tab, the guest click is still a recent user gesture most of the time
host.addEventListener('open-url', ({ detail: url }) => {
    if (!/^https?:\/\//i.test(url)) return;
    if (!openTab(url)) notify('Open link', `Click here to open ${url}`, { url });
});

// Sound: browsers only start audio after a user gesture
function startAudio() {
    const { speaker_adapter } = emulator as unknown as { speaker_adapter?: { audio_context: AudioContext } };
    const context = speaker_adapter?.audio_context;
    if (context?.state === 'suspended') context.resume();
}
window.addEventListener('pointerdown', startAudio, true);
window.addEventListener('keydown', startAudio, true);

function imageCanvas({ width, height, data }: Image) {
    const canvas = Object.assign(document.createElement('canvas'), { width, height });
    canvas.getContext('2d')?.putImageData(new ImageData(data, width, height), 0, 0);
    return canvas;
}

// Hardware pointer: the pointer Windows sets is the browser's cursor over the screen, so it moves at native speed even
// when Windows is busy, 'none' (v86's default) while Windows draws one itself
const screenCanvas = screen.querySelector('canvas') as HTMLCanvasElement;
const cursorUrls = new Map<string, string>();
host.addEventListener('pointer', ({ detail: pointer }) => {
    if (!pointer) return void (screenCanvas.style.cursor = 'none');
    if (!cursorUrls.has(pointer.key)) cursorUrls.set(pointer.key, imageCanvas(pointer).toDataURL());
    screenCanvas.style.cursor = `url(${cursorUrls.get(pointer.key)}) ${pointer.x} ${pointer.y}, auto`;
});

// Clipboard: guest to host, written on the next user interaction when the browser holds it back
function imageToPng(image: Image) {
    const canvas = imageCanvas(image);
    return new Promise<Blob>((resolve, reject) =>
        canvas.toBlob((blob) => (blob ? resolve(blob) : reject()), 'image/png'),
    );
}

let pendingCopy: { items: Record<string, Blob | Promise<Blob>>; text?: string } | null = null;
function writeClipboard() {
    if (!pendingCopy || !navigator.clipboard) return;
    const copy = pendingCopy;
    const write = window.ClipboardItem
        ? navigator.clipboard.write([new ClipboardItem(copy.items)])
        : navigator.clipboard.writeText(copy.text ?? '');
    write.then(
        () => pendingCopy === copy && (pendingCopy = null),
        () => {}, // retried on the next user interaction
    );
}
host.addEventListener('clipboard', ({ detail: { text, html, image } }) => {
    const items: Record<string, Blob | Promise<Blob>> = {};
    if (text) items['text/plain'] = new Blob([text], { type: 'text/plain' });
    if (html) items['text/html'] = new Blob([html], { type: 'text/html' });
    if (image) items['image/png'] = imageToPng(image);
    pendingCopy = { items, text };
    writeClipboard();
});
window.addEventListener('pointerdown', writeClipboard, true);
window.addEventListener('focus', writeClipboard);

// Clipboard: host to guest, the paste shortcut is held back until the guest has the clipboard
async function decodeImage(blob: Blob) {
    try {
        const bitmap = await createImageBitmap(blob);
        const { width, height } = bitmap;
        const context = Object.assign(document.createElement('canvas'), { width, height }).getContext('2d')!;
        context.fillStyle = '#fff'; // the guest has no alpha
        context.fillRect(0, 0, width, height);
        context.drawImage(bitmap, 0, 0);
        return context.getImageData(0, 0, width, height);
    } catch {
        return null;
    }
}

interface PastedData {
    text?: string;
    html?: string;
    image?: Blob | null;
}

async function readClipboard(): Promise<PastedData> {
    try {
        const [item] = await navigator.clipboard.read();
        const get = (type: string) => (item.types.includes(type) ? item.getType(type) : null);
        const imageType = item.types.find((type) => type.startsWith('image/'));
        return {
            text: await (await get('text/plain'))?.text(),
            html: await (await get('text/html'))?.text(),
            image: imageType ? await item.getType(imageType) : null,
        };
    } catch {
        return {};
    }
}

let pasteData: PastedData | null = null;
document.addEventListener('paste', (event) => {
    const data = event.clipboardData;
    if (data) {
        pasteData = {
            text: data.getData('text/plain'),
            html: data.getData('text/html'),
            image: [...data.files].find((file) => file.type.startsWith('image/')),
        };
    }
    event.preventDefault();
});

async function paste() {
    pasteData = null;
    // Let the browser fire a paste event, fall back to the async clipboard API
    await new Promise((resolve) => setTimeout(resolve, 50));
    const { text, html, image } = pasteData ?? (await readClipboard());
    const clip: Clipboard = { text, html, image: image && (await decodeImage(image)) };
    if (clip.text || clip.html || clip.image) {
        await Promise.race([host.setClipboard(clip), new Promise((resolve) => setTimeout(resolve, 5000))]);
    }
    emulator.keyboard_send_scancodes([0x2f, 0xaf]); // V, the guest already holds Ctrl
}

// Keyboard: Cmd acts as Ctrl on macOS, and macOS drops key ups while Cmd is held
let metaKeys: Set<string> | null = null;
window.addEventListener(
    'keydown',
    (event) => {
        if (event.target instanceof HTMLElement && event.target.closest('#vm-menu, #vm-stats')) return;
        if (IS_MAC && event.key === 'Meta') {
            event.stopImmediatePropagation();
            event.preventDefault();
            if (!metaKeys) emulator.keyboard_send_scancodes([0x1d]);
            metaKeys = new Set();
            return;
        }
        if (metaKeys && event.isTrusted) metaKeys.add(event.code);
        if ((event.ctrlKey || (IS_MAC && event.metaKey)) && event.code === 'KeyV' && !event.repeat && host.agentAlive) {
            event.stopImmediatePropagation(); // v86 would prevent the paste event
            paste();
        }
    },
    true,
);
window.addEventListener(
    'keyup',
    (event) => {
        if (IS_MAC && event.key === 'Meta' && metaKeys) {
            event.stopImmediatePropagation();
            event.preventDefault();
            for (const code of metaKeys) window.dispatchEvent(new KeyboardEvent('keyup', { code, key: code }));
            emulator.keyboard_send_scancodes([0x9d]);
            metaKeys = null;
        } else if (metaKeys) {
            metaKeys.delete(event.code);
        }
    },
    true,
);
window.addEventListener('blur', () => {
    if (!metaKeys) return;
    emulator.keyboard_send_scancodes([0x9d]);
    metaKeys = null;
});

// Drag and drop files onto the desktop
const hasFiles = (event: DragEvent) => event.dataTransfer?.types.includes('Files');
let dragDepth = 0;
window.addEventListener('dragenter', (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepth++;
    drop.classList.add('is-visible');
});
window.addEventListener('dragleave', (event) => {
    if (!hasFiles(event)) return;
    if (--dragDepth <= 0) drop.classList.remove('is-visible');
});
window.addEventListener('dragover', (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    event.dataTransfer!.dropEffect = 'copy';
});
window.addEventListener('drop', async (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepth = 0;
    drop.classList.remove('is-visible');
    if (!host.agentAlive) return notify('Windows is starting', 'Try dropping the files again in a moment.');

    const files = [...event.dataTransfer!.files].filter((file) => file.size || file.type);
    const total = files.reduce((sum, file) => sum + file.size, 0);
    if (!files.length) return;
    if (total > MAX_DROP_BYTES) {
        return notify('Files too large', `You can drop up to ${formatBytes(MAX_DROP_BYTES)} at a time.`);
    }
    let done = 0;
    for (const file of files) {
        const data = new Uint8Array(await file.arrayBuffer());
        await host.sendFile(file.name, data, (progress) => {
            const percent = Math.floor(((done + progress * file.size) / Math.max(total, 1)) * 100);
            notify('Copying to the desktop', `${file.name} - ${percent}%`, { sticky: true });
        });
        done += file.size;
    }
    notify('Copy complete', `${files.length === 1 ? files[0].name : `${files.length} files`} copied to the desktop.`);
});
