/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { fetchResponse, showToast } from 'plaatui';
import {
    type AuthConfigResponse,
    type AuthValidateResponse,
    type LoginResponse,
    type OidcCallbackBody,
    type OidcCallbackResponse,
    type Report,
    type User,
} from '../../src-gen/api.ts';
import { t } from './i18n.service.ts';

const TOKEN_KEY = 'token';

// undefined = loading, null = not authenticated, User = authenticated
export const $authUser = signal<User | null | undefined>(undefined);
export const $currentSessionId = signal<string | null>(null);
export const $authConfig = signal<AuthConfigResponse>({
    passwordEnabled: true,
    passwordResetEnabled: false,
    oidcRolesSynced: false,
});

export function getToken(): string | null {
    return localStorage.getItem(TOKEN_KEY);
}

async function applyValidate(token: string): Promise<boolean> {
    const res = await fetchResponse(`/api/auth/validate`, {
        headers: { Authorization: `Bearer ${token}` },
    });
    if (!res.ok) {
        // Keep the token when the server is down for a moment
        if (res.status === 401) localStorage.removeItem(TOKEN_KEY);
        return false;
    }
    const { user, session }: AuthValidateResponse = await res.json();
    $authUser.value = user;
    $currentSessionId.value = session.id;
    return true;
}

async function loadAuthConfig() {
    const res = await fetchResponse(`/api/auth/config`);
    if (res.ok) $authConfig.value = await res.json();
}

export async function initAuth() {
    await loadAuthConfig();
    const token = getToken();
    if (!token) {
        $authUser.value = null;
        return;
    }
    if (!(await applyValidate(token))) $authUser.value = null;
}

export async function authFetch(url: string, init: RequestInit = {}): Promise<Response> {
    const token = getToken();
    const headers = new Headers(init.headers);
    if (token) headers.set('Authorization', `Bearer ${token}`);
    const res = await fetchResponse(url, { ...init, headers });
    // The session has ended, go back to the login page
    if (res.status === 401 && token === getToken()) clearSession();
    // Lists stay empty when they can't load, so tell why
    if (res.status >= 500 && !init.method) showToast(t('app.load_error'), { error: true });
    return res;
}

export type LoginResult = 'success' | 'error' | 'rate_limited' | 'failed';

export async function login(email: string, password: string): Promise<LoginResult> {
    const res = await fetchResponse(`/api/auth/login`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ email, password }),
    });
    if (res.status === 429) return 'rate_limited';
    if (res.status >= 500) return 'failed';
    if (!res.ok) return 'error';
    await applyLogin(res);
    return 'success';
}

export type ForgotPasswordResult = 'success' | 'error' | 'rate_limited';

export async function forgotPassword(email: string): Promise<ForgotPasswordResult> {
    const res = await fetchResponse(`/api/auth/forgot-password`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ email }),
    });
    if (res.status === 429) return 'rate_limited';
    return res.ok ? 'success' : 'error';
}

export async function resetPassword(token: string, password: string): Promise<{ ok: boolean; report: Report | null }> {
    const res = await fetchResponse(`/api/auth/reset-password`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ token, password }),
    });
    if (!res.ok) return { ok: false, report: await res.json().catch(() => ({})) };
    // The reset ended all sessions
    clearSession();
    return { ok: true, report: null };
}

// Redirects to the OIDC provider, which redirects back to /auth/callback
export function loginWithOidc() {
    window.location.href = '/api/auth/oidc/authorize';
}

// The Android app opens this link to collect a login that it started in the browser
const APP_LOGIN_URL = 'nl.bplaat.plaatnotes://oidc';

export type OidcLoginResult = { type: 'success' } | { type: 'app'; url: string } | { type: 'error' | 'rejected' };

export async function finishOidcLogin(params: OidcCallbackBody): Promise<OidcLoginResult> {
    const res = await fetchResponse(`/api/auth/oidc/callback`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ code: params.code, state: params.state }),
    });
    if (res.status === 403) return { type: 'rejected' };
    if (!res.ok) return { type: 'error' };
    const { token, appCode }: OidcCallbackResponse = await res.json();
    if (appCode) return { type: 'app', url: `${APP_LOGIN_URL}?code=${encodeURIComponent(appCode)}` };
    if (!token) return { type: 'error' };
    await applyToken(token);
    return { type: 'success' };
}

async function applyLogin(res: Response) {
    const { token }: LoginResponse = await res.json();
    await applyToken(token);
}

async function applyToken(token: string) {
    localStorage.setItem(TOKEN_KEY, token);
    await applyValidate(token);
}

// Admin only: start a session as another user (impersonation). Replaces the current session token.
export async function loginAsUser(userId: string): Promise<boolean> {
    const res = await authFetch(`/api/users/${userId}/login`, { method: 'POST' });
    if (!res.ok) return false;
    await applyLogin(res);
    return true;
}

export async function logout() {
    await authFetch(`/api/auth/logout`, { method: 'POST' });
    clearSession();
}

function clearSession() {
    localStorage.removeItem(TOKEN_KEY);
    $authUser.value = null;
    $currentSessionId.value = null;
}
