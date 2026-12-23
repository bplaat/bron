/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import {
    type AuthConfigResponse,
    type LoginResponse,
    type LogoutResponse,
    type Report,
    type SessionResponse,
    type User,
} from '../../src-gen/api.ts';
import { apiFetch } from './api.ts';

// undefined = loading, null = not authenticated, User = authenticated
export const $authUser = signal<User | null | undefined>(undefined);
export const $currentSessionId = signal<string | null>(null);
export const $mailEnabled = signal(false);
export const $passwordResetEnabled = signal(false);

async function loadSession(): Promise<boolean> {
    const res = await apiFetch('/api/auth/session');
    if (!res.ok) return false;
    const { user, session, mailEnabled }: SessionResponse = await res.json();
    $authUser.value = user;
    $mailEnabled.value = mailEnabled;
    $currentSessionId.value = session.id;
    return true;
}

async function loadAuthConfig() {
    const res = await apiFetch('/api/auth/config');
    if (!res.ok) return;
    const { passwordResetEnabled }: AuthConfigResponse = await res.json();
    $passwordResetEnabled.value = passwordResetEnabled;
}

export async function initAuth() {
    const [loggedIn] = await Promise.all([loadSession(), loadAuthConfig()]);
    if (!loggedIn) $authUser.value = null;
}

export type LoginResult =
    | { type: 'success' }
    | { type: 'mfa'; mfaToken: string }
    | { type: 'error' | 'rate_limited' | 'failed' };

async function handleLogin(res: Response): Promise<LoginResult> {
    if (res.status === 429) return { type: 'rate_limited' };
    if (res.status >= 500) return { type: 'failed' };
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

export type ForgotPasswordResult = 'success' | 'error' | 'rate_limited';

export async function forgotPassword(login: string): Promise<ForgotPasswordResult> {
    const res = await apiFetch('/api/auth/forgot-password', { method: 'POST', json: { login } });
    if (res.status === 429) return 'rate_limited';
    return res.ok ? 'success' : 'error';
}

export async function resetPassword(token: string, password: string): Promise<{ ok: boolean; report: Report | null }> {
    const res = await apiFetch('/api/auth/reset-password', { method: 'POST', json: { token, password } });
    if (!res.ok) return { ok: false, report: await res.json().catch(() => ({})) };
    // The reset ended all sessions
    $authUser.value = null;
    $currentSessionId.value = null;
    return { ok: true, report: null };
}

// Logs out, returns where an app asked to continue after the logout, or null when it failed
export async function logout(
    params: { clientId?: string; postLogoutRedirectUri?: string; state?: string } = {},
): Promise<LogoutResponse | null> {
    const res = await apiFetch('/api/auth/logout', { method: 'POST', json: params });
    // Without a session there is nothing left to end
    if (!res.ok && res.status !== 401) return null;
    const response: LogoutResponse = res.ok ? await res.json() : {};
    $authUser.value = null;
    $currentSessionId.value = null;
    return response;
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
