/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type User } from '../../src-gen/api.ts';

const TOKEN_KEY = 'token';

// undefined = loading, null = not logged in
export const $authUser = signal<User | null | undefined>(undefined);
export const $currentSessionId = signal<string | null>(null);

// The desktop app shows this web app in its own webview
export const isDesktop = () => 'ipc' in window;

// On macOS the page also draws the title bar
export const hasInsetTitleBar = () => isDesktop() && /Mac/.test(navigator.platform);

export function getToken(): string | null {
    return localStorage.getItem(TOKEN_KEY);
}

export function setToken(token: string) {
    localStorage.setItem(TOKEN_KEY, token);
}

export function clearSession() {
    localStorage.removeItem(TOKEN_KEY);
    $authUser.value = null;
    $currentSessionId.value = null;
}
