/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type LoginResponse, type LogoutResponse, type SessionResponse, type User } from '../../src-gen/api.ts';
import { apiFetch } from './api.ts';

// undefined = loading, null = not authenticated, User = authenticated
export const $authUser = signal<User | null | undefined>(undefined);
export const $currentSessionId = signal<string | null>(null);
export const $mailEnabled = signal(false);

async function loadSession(): Promise<boolean> {
    const res = await apiFetch('/api/auth/session');
    if (!res.ok) return false;
    const { user, session, mailEnabled }: SessionResponse = await res.json();
    $authUser.value = user;
    $mailEnabled.value = mailEnabled;
    $currentSessionId.value = session.id;
    return true;
}

export async function initAuth() {
    if (!(await loadSession())) $authUser.value = null;
}

export type LoginResult = { type: 'success' } | { type: 'mfa'; mfaToken: string } | { type: 'error' | 'rate_limited' };

async function handleLogin(res: Response): Promise<LoginResult> {
    if (res.status === 429) return { type: 'rate_limited' };
    if (!res.ok) return { type: 'error' };
    const { user, mfaToken }: LoginResponse = await res.json();
    if (mfaToken) return { type: 'mfa', mfaToken };
    if (!user || !(await loadSession())) return { type: 'error' };
    return { type: 'success' };
}

export async function login(login: string, password: string): Promise<LoginResult> {
    return handleLogin(await apiFetch('/api/auth/login', { method: 'POST', json: { login, password } }));
}

export async function loginMfa(mfaToken: string, code: string): Promise<LoginResult> {
    return handleLogin(await apiFetch('/api/auth/login/mfa', { method: 'POST', json: { mfaToken, code } }));
}

export async function verifyEmail(token: string): Promise<boolean> {
    const res = await apiFetch('/api/auth/verify-email', { method: 'POST', json: { token } });
    if (res.ok && $authUser.value) await loadSession();
    return res.ok;
}

// Logs out, returns where an app asked to continue after the logout
export async function logout(
    params: { clientId?: string; postLogoutRedirectUri?: string; state?: string } = {},
): Promise<string | undefined> {
    const res = await apiFetch('/api/auth/logout', { method: 'POST', json: params });
    const { redirectUrl }: LogoutResponse = res.ok ? await res.json() : {};
    $authUser.value = null;
    $currentSessionId.value = null;
    return redirectUrl;
}

// Server pages the login can return to, other paths are pages of this app
const SERVER_PATHS = ['/oauth/authorize', '/forward-auth/start'];

// The local path to continue to after login, never another origin
export function safeNext(next: string | null): string {
    if (!next || !next.startsWith('/') || next.startsWith('//') || next.startsWith('/\\')) return '/';
    return next;
}

export function continueTo(next: string, navigate: (to: string, options?: { replace?: boolean }) => void) {
    if (SERVER_PATHS.some((path) => next.startsWith(path))) {
        window.location.assign(next);
    } else {
        navigate(next, { replace: true });
    }
}
