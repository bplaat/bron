/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { createApi } from 'plaatui';
import { accountConfig } from './config.ts';
import { type AuthConfig, type Session, type User } from './types.ts';

// undefined = loading, null = not authenticated, User = authenticated
export const $authUser = signal<User | null | undefined>(undefined);
export const $currentSessionId = signal<string | null>(null);
export const $authConfig = signal<AuthConfig>({
    passwordEnabled: true,
    passwordResetEnabled: false,
    oidcRolesSynced: false,
});

// The API requests of the app, with the session cookie
export const { apiFetch, apiJson } = createApi({
    csrf: 'plaatui',
    onUnauthorized: clearSession,
    loadErrorMessage: () => accountConfig().i18n.t('app.load_error'),
});

function clearSession() {
    $authUser.value = null;
    $currentSessionId.value = null;
}

// Load the user of the session cookie, returns whether there is one
async function loadSession(): Promise<boolean> {
    const res = await apiFetch('/api/auth/validate');
    if (!res.ok) return false;
    const { user, session }: { user: User; session: Session } = await res.json();
    $authUser.value = user;
    $currentSessionId.value = session.id;
    return true;
}

export async function initAuth() {
    // Sessions were bearer tokens in local storage before they became HttpOnly cookies
    localStorage.removeItem('token');
    const res = await apiFetch('/api/auth/config');
    if (res.ok) $authConfig.value = await res.json();
    if (!(await loadSession())) clearSession();
}

export type LoginResult = 'success' | 'error' | 'rate_limited' | 'failed';

export async function login(email: string, password: string): Promise<LoginResult> {
    const res = await apiFetch('/api/auth/login', { method: 'POST', json: { email, password } });
    if (res.status === 429) return 'rate_limited';
    if (res.status >= 500) return 'failed';
    if (!res.ok) return 'error';
    await loadSession();
    return 'success';
}

export type ForgotPasswordResult = 'success' | 'error' | 'rate_limited';

export async function forgotPassword(email: string): Promise<ForgotPasswordResult> {
    const res = await apiFetch('/api/auth/forgot-password', { method: 'POST', json: { email } });
    if (res.status === 429) return 'rate_limited';
    return res.ok ? 'success' : 'error';
}

export async function resetPassword(token: string, password: string) {
    const result = await apiJson<void>('/api/auth/reset-password', 'POST', { token, password });
    // The reset ended all sessions
    if (!result.report) clearSession();
    return result;
}

// Redirects to the OIDC provider, which redirects back to /auth/callback
export function loginWithOidc() {
    window.location.href = '/api/auth/oidc/authorize';
}

export type OidcLoginResult = { type: 'success' } | { type: 'app'; url: string } | { type: 'error' | 'rejected' };

export async function finishOidcLogin(code: string, state: string): Promise<OidcLoginResult> {
    const res = await apiFetch('/api/auth/oidc/callback', { method: 'POST', json: { code, state } });
    if (res.status === 403) return { type: 'rejected' };
    if (!res.ok) return { type: 'error' };
    const { appCode }: { appCode?: string } = await res.json();
    const { appLoginUrl } = accountConfig();
    if (appCode && appLoginUrl) return { type: 'app', url: `${appLoginUrl}?code=${encodeURIComponent(appCode)}` };
    return (await loadSession()) ? { type: 'success' } : { type: 'error' };
}

// Admins can log in as another user, the new session replaces the current one
export async function loginAsUser(userId: string): Promise<boolean> {
    const res = await apiFetch(`/api/users/${userId}/login`, { method: 'POST' });
    return res.ok && (await loadSession());
}

export async function logout() {
    await apiFetch('/api/auth/logout', { method: 'POST' });
    clearSession();
}
