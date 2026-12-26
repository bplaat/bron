/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type DesktopOidcResponse, type DesktopResponse, type ItemType, type User } from '../../src-gen/api.ts';
import { getJson, request, type Result, sendJson, withQuery } from './api.service.ts';
import { t } from './i18n.service.ts';
import { resetLikes } from './library.service.ts';
import { showToast } from './toast.service.ts';

const APPEARANCE_KEY = 'appearance';
export type Appearance = Pick<User, 'theme' | 'language'>;

// The desktop app has no accounts, only this user that has everything on the computer
export function desktopUser(): User {
    const appearance: Partial<Appearance> = JSON.parse(localStorage.getItem(APPEARANCE_KEY) ?? '{}');
    return {
        id: '00000000-0000-0000-0000-000000000000',
        firstName: '',
        lastName: '',
        email: '',
        role: 'admin',
        theme: appearance.theme ?? 'system',
        language: appearance.language ?? 'system',
        oidcLinked: false,
        createdAt: '',
        updatedAt: '',
    };
}

export function saveDesktopAppearance({ theme, language }: Appearance) {
    localStorage.setItem(APPEARANCE_KEY, JSON.stringify({ theme, language }));
}

// State of the desktop app, only loaded in the desktop app
export const $desktop = signal<DesktopResponse | null>(null);

export async function loadDesktop() {
    $desktop.value = await getJson<DesktopResponse>('/api/desktop').catch(() => $desktop.value);
}

async function update(url: string, method: string, body?: unknown): Promise<Result<DesktopResponse>> {
    const result = await sendJson<DesktopResponse>(url, method, body);
    if (result.data) $desktop.value = result.data;
    return result;
}

export async function pickFolder() {
    await request('/api/desktop/folder', { method: 'POST' });
}

export async function loginToServer(url: string, email: string, password: string): Promise<Response> {
    const res = await request('/api/desktop/server', { method: 'POST', body: { url, email, password } });
    if (res.ok) {
        $desktop.value = await res.json();
        resetChanges();
    }
    return res;
}

// The login methods of a server
export function getServerConfig(url: string): Promise<Response> {
    return request(withQuery('/api/desktop/server/config', { url }));
}

// The app opens the login page in the browser, returns it to open it again
export async function startOidcLogin(url: string): Promise<string | null> {
    const { data } = await sendJson<DesktopOidcResponse>('/api/desktop/server/oidc', 'POST', { url });
    await loadDesktop();
    return data?.authorizeUrl ?? null;
}

export async function logoutOfServer() {
    const { data } = await update('/api/desktop/server', 'DELETE');
    if (data) resetChanges();
    else showToast(t('app.save_error'), { error: true });
}

// Artists without a photo are looked up at Spotify with the app of the user
export function saveSpotify(clientId: string, clientSecret: string): Promise<Result<DesktopResponse>> {
    return update('/api/desktop/spotify', 'PUT', { clientId, clientSecret });
}

export async function removeSpotify() {
    const { data } = await update('/api/desktop/spotify', 'DELETE');
    if (!data) showToast(t('app.save_error'), { error: true });
}

export async function syncNow() {
    await request('/api/desktop/sync', { method: 'POST' });
    await loadDesktop();
}

// Pins that were changed on this page, see the likes in library.service.ts
const $pins = signal<ReadonlyMap<string, boolean>>(new Map());

// The user has other likes and pins after logging in or out
function resetChanges() {
    resetLikes();
    $pins.value = new Map();
}

export function isPinned(item: { id: string; pinned?: boolean }): boolean {
    return $pins.value.get(item.id) ?? item.pinned ?? false;
}

export async function setPinned(itemType: ItemType, itemId: string | undefined, pinned: boolean) {
    const { data } = await update('/api/desktop/pins', 'PUT', { itemType, itemId, pinned });
    if (data && itemId) $pins.value = new Map($pins.value).set(itemId, pinned);
    if (!data) showToast(t('app.save_error'), { error: true });
}
