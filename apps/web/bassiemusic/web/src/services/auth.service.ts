/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import {
    type AuthConfigResponse,
    type AuthValidateResponse,
    type LoginResponse,
    type OidcCallbackResponse,
    type Report,
} from '../../src-gen/api.ts';
import { ApiError, getJson, request, sendJson } from './api.service.ts';
import { desktopUser } from './desktop.service.ts';
import { refreshMediaToken } from './media.service.ts';
import { $authUser, $currentSessionId, clearSession, getToken, isDesktop, setToken } from './session.service.ts';

export const $authConfig = signal<AuthConfigResponse>({
    passwordEnabled: true,
    passwordResetEnabled: false,
    oidcRolesSynced: false,
});
export const $unreachable = signal(false);

export async function initAuth() {
    $unreachable.value = false;
    if (isDesktop()) {
        $authUser.value = desktopUser();
        return;
    }
    try {
        $authConfig.value = await getJson<AuthConfigResponse>('/api/auth/config');
        if (getToken()) await startSession();
        else $authUser.value = null;
    } catch (err) {
        if (err instanceof ApiError && err.status === 401) $authUser.value = null;
        else $unreachable.value = true;
    }
}

async function startSession() {
    const [{ user, session }] = await Promise.all([
        getJson<AuthValidateResponse>('/api/auth/validate'),
        refreshMediaToken(),
    ]);
    $currentSessionId.value = session.id;
    $authUser.value = user;
}

async function startSessionWith(token: string) {
    setToken(token);
    try {
        await startSession();
    } catch {
        $unreachable.value = true;
    }
}

export type LoginResult = 'success' | 'error' | 'rate_limited' | 'failed';

export async function login(email: string, password: string): Promise<LoginResult> {
    const res = await request('/api/auth/login', { method: 'POST', body: { email, password } });
    if (res.status === 429) return 'rate_limited';
    if (res.status >= 500) return 'failed';
    if (!res.ok) return 'error';
    const { token }: LoginResponse = await res.json();
    await startSessionWith(token);
    return 'success';
}

export type ForgotPasswordResult = 'success' | 'error' | 'rate_limited';

export async function forgotPassword(email: string): Promise<ForgotPasswordResult> {
    const res = await request('/api/auth/forgot-password', { method: 'POST', body: { email } });
    if (res.status === 429) return 'rate_limited';
    return res.ok ? 'success' : 'error';
}

export async function resetPassword(token: string, password: string): Promise<Report | null> {
    const { report } = await sendJson('/api/auth/reset-password', 'POST', { token, password });
    // The reset ended all sessions
    if (!report) clearSession();
    return report;
}

// Redirects to the OIDC provider, which redirects back to /auth/callback
export function loginWithOidc() {
    window.location.href = '/api/auth/oidc/authorize';
}

// The Android app opens this link to collect a login that it started in the browser, the desktop app
// waits for it on a port of this computer
const APP_LOGIN_URL = 'nl.plaatsoft.bassiemusic://oidc';

function appLoginUrl(appCode: string, appPort?: number): string {
    const url = appPort ? `http://127.0.0.1:${appPort}/oidc` : APP_LOGIN_URL;
    return `${url}?code=${encodeURIComponent(appCode)}`;
}

export type OidcLoginResult = { type: 'success' | 'error' | 'rejected' } | { type: 'app'; url: string };

export async function finishOidcLogin(code: string, state: string): Promise<OidcLoginResult> {
    const res = await request('/api/auth/oidc/callback', { method: 'POST', body: { code, state } });
    if (res.status === 403) return { type: 'rejected' };
    if (!res.ok) return { type: 'error' };
    const { token, appCode, appPort }: OidcCallbackResponse = await res.json();
    if (appCode) return { type: 'app', url: appLoginUrl(appCode, appPort) };
    if (!token) return { type: 'error' };
    await startSessionWith(token);
    return { type: 'success' };
}

// Admin only: replaces the current session with one of another user
export async function loginAsUser(userId: string): Promise<boolean> {
    const { data } = await sendJson<LoginResponse>(`/api/users/${userId}/login`, 'POST', undefined);
    if (!data) return false;
    // Let the player and pages of the old user close first
    $authUser.value = undefined;
    await startSessionWith(data.token);
    return true;
}

export async function logout() {
    await request('/api/auth/logout', { method: 'POST' });
    clearSession();
}
