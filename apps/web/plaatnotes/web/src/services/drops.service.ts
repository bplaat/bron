/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import {
    type Device,
    type DeviceIndexResponse,
    type FileDrop,
    type FileDropIndexResponse,
    type PushConfigResponse,
} from '../../src-gen/api.ts';
import { $authUser, authFetch, getToken } from './auth.service.ts';

// Bumped when a push notification of a drop arrives, so open lists load again
export const $dropsChanged = signal(0);

// The recipient of a drop: a device of the user, all devices of the user or another user
export type DropTarget = { deviceId?: string; email?: string };

function userUrl(path: string): string {
    return `/api/users/${$authUser.value!.id}${path}`;
}

function deviceKey(): string {
    return `drop-device-${$authUser.value!.id}`;
}

// The id of this browser as a device, stored per user
export function getDeviceId(): string | null {
    return localStorage.getItem(deviceKey());
}

// A name like "Firefox on Windows" for this browser
function browserName(): string {
    const ua = navigator.userAgent;
    const browser = /Edg\//.test(ua)
        ? 'Edge'
        : /Firefox\//.test(ua)
          ? 'Firefox'
          : /Chrome\//.test(ua)
            ? 'Chrome'
            : /Safari\//.test(ua)
              ? 'Safari'
              : 'Browser';
    const os = /Android/.test(ua)
        ? 'Android'
        : /iPhone|iPad/.test(ua)
          ? 'iOS'
          : /Mac OS X/.test(ua)
            ? 'macOS'
            : /Windows/.test(ua)
              ? 'Windows'
              : /Linux/.test(ua)
                ? 'Linux'
                : null;
    return os ? `${browser} on ${os}` : browser;
}

export async function listDevices(): Promise<Device[]> {
    const res = await authFetch(userUrl('/devices'));
    if (!res.ok) return [];
    return ((await res.json()) as DeviceIndexResponse).data;
}

// The devices of the user, with this browser registered as one of them
export async function ensureDevice(): Promise<Device[]> {
    const devices = await listDevices();
    const deviceId = getDeviceId();
    if (deviceId && devices.some((device) => device.id === deviceId)) return devices;
    const res = await authFetch(userUrl('/devices'), {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: browserName(), platform: 'web' }),
    });
    if (!res.ok) return devices;
    const device: Device = await res.json();
    localStorage.setItem(deviceKey(), device.id);
    return [...devices, device];
}

export async function updateDevice(device: Device, name: string, pushToken?: string): Promise<Device | null> {
    const res = await authFetch(`/api/devices/${device.id}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name, pushToken }),
    });
    return res.ok ? res.json() : null;
}

export async function deleteDevice(device: Device): Promise<boolean> {
    const res = await authFetch(`/api/devices/${device.id}`, { method: 'DELETE' });
    if (res.ok && device.id === getDeviceId()) localStorage.removeItem(deviceKey());
    return res.ok;
}

export async function listReceivedDrops(): Promise<FileDrop[]> {
    const res = await authFetch(userUrl('/drops'));
    if (!res.ok) return [];
    return ((await res.json()) as FileDropIndexResponse).data;
}

export async function listSentDrops(): Promise<FileDrop[]> {
    const res = await authFetch(userUrl('/drops/sent'));
    if (!res.ok) return [];
    return ((await res.json()) as FileDropIndexResponse).data;
}

function targetParams(target: DropTarget): Record<string, string> {
    const params: Record<string, string> = {};
    if (target.email) params.recipientEmail = target.email;
    if (target.deviceId) params.recipientDeviceId = target.deviceId;
    const senderDeviceId = getDeviceId();
    if (senderDeviceId) params.senderDeviceId = senderDeviceId;
    return params;
}

export type SendResult = { drop: FileDrop } | { error: 'too_large' | 'not_found' | 'failed' };

function sendResult(status: number, body: string): SendResult {
    if (status === 201) return { drop: JSON.parse(body) };
    if (status === 413) return { error: 'too_large' };
    if (status === 400 && body.includes('not_found')) return { error: 'not_found' };
    return { error: 'failed' };
}

// The largest request body the server reads
const DROP_FILE_MAX_SIZE = 64 * 1024 * 1024;

// Upload a file with progress, XMLHttpRequest is used because fetch has no upload progress
export function sendFile(file: File, target: DropTarget, onProgress: (fraction: number) => void): Promise<SendResult> {
    if (file.size > DROP_FILE_MAX_SIZE) return Promise.resolve({ error: 'too_large' });
    const params = new URLSearchParams({ name: file.name, ...targetParams(target) });
    return new Promise((resolve) => {
        const xhr = new XMLHttpRequest();
        xhr.open('POST', `${userUrl('/drops')}?${params}`);
        xhr.setRequestHeader('Authorization', `Bearer ${getToken()}`);
        xhr.setRequestHeader('Content-Type', file.type || 'application/octet-stream');
        xhr.upload.onprogress = (event) => event.lengthComputable && onProgress(event.loaded / event.total);
        xhr.onload = () => resolve(sendResult(xhr.status, xhr.responseText));
        xhr.onerror = () => resolve({ error: 'failed' });
        xhr.send(file);
    });
}

export async function sendText(text: string, target: DropTarget): Promise<SendResult> {
    const res = await authFetch(userUrl('/drops/text'), {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ text, ...targetParams(target) }),
    });
    return sendResult(res.status, await res.text());
}

// Save the file of a drop with the download of the browser
export async function downloadDrop(drop: FileDrop): Promise<boolean> {
    const res = await authFetch(`/api/drops/${drop.id}/file`);
    if (!res.ok) return false;
    const url = URL.createObjectURL(await res.blob());
    const link = document.createElement('a');
    link.href = url;
    link.download = drop.name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return true;
}

export async function deleteDrop(drop: FileDrop): Promise<boolean> {
    const res = await authFetch(`/api/drops/${drop.id}`, { method: 'DELETE' });
    return res.ok;
}

// MARK: Push notifications
export type PushState = 'unsupported' | 'unavailable' | 'denied' | 'off' | 'on';

let pushConfig: PushConfigResponse | null = null;

async function loadPushConfig(): Promise<PushConfigResponse> {
    if (!pushConfig) {
        const res = await authFetch('/api/push/config');
        pushConfig = res.ok ? await res.json() : {};
    }
    return pushConfig!;
}

// Whether this browser gets push notifications of drops
export async function getPushState(): Promise<PushState> {
    if (!('serviceWorker' in navigator) || !('PushManager' in window) || !('Notification' in window)) {
        return 'unsupported';
    }
    if (!(await loadPushConfig()).firebase) return 'unavailable';
    if (Notification.permission === 'denied') return 'denied';
    return Notification.permission === 'granted' ? 'on' : 'off';
}

// The service worker tells the open app about a new drop instead of showing a notification
let listening = false;
function listenForDrops() {
    if (listening) return;
    listening = true;
    navigator.serviceWorker.addEventListener('message', (event) => {
        if (event.data?.type === 'drop') $dropsChanged.value++;
    });
}

// Get a push token from Firebase and store it at the device of this browser. Asks for permission
// when `ask` is set, otherwise only refreshes a token that is allowed already.
export async function enablePush(device: Device, ask: boolean): Promise<PushState> {
    const state = await getPushState();
    if (state === 'unsupported' || state === 'unavailable' || state === 'denied') return state;
    if (state === 'off') {
        if (!ask || (await Notification.requestPermission()) !== 'granted') return await getPushState();
    }

    // Firebase is only loaded when push notifications are used
    const [{ initializeApp }, { getMessaging, getToken: getPushToken }] = await Promise.all([
        import('@firebase/app'),
        import('@firebase/messaging'),
    ]);
    const registration = await navigator.serviceWorker.register('/push-sw.js');
    const { vapidKey, ...firebaseConfig } = pushConfig!.firebase!;
    const messaging = getMessaging(initializeApp(firebaseConfig));
    const token = await getPushToken(messaging, { serviceWorkerRegistration: registration, vapidKey });
    await updateDevice(device, device.name, token);
    listenForDrops();
    return 'on';
}
