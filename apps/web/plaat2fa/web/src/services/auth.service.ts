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
    type OidcCallbackBody,
    type OidcCallbackResponse,
    type User,
} from '../../src-gen/api.ts';

const TOKEN_KEY = 'token';

// undefined = loading, null = not authenticated, User = authenticated
export const $authUser = signal<User | null | undefined>(undefined);
export const $currentSessionId = signal<string | null>(null);
export const $authConfig = signal<AuthConfigResponse>({ passwordEnabled: true, oidcRolesSynced: false });

export function getToken(): string | null {
    return localStorage.getItem(TOKEN_KEY);
}

async function applyValidate(token: string): Promise<boolean> {
    const res = await fetch(`/api/auth/validate`, {
        headers: { Authorization: `Bearer ${token}` },
    });
    if (!res.ok) return false;
    const { user, session }: AuthValidateResponse = await res.json();
    $authUser.value = user;
    $currentSessionId.value = session.id;
    return true;
}

async function loadAuthConfig() {
    const res = await fetch(`/api/auth/config`);
    if (res.ok) $authConfig.value = await res.json();
}

export async function initAuth() {
    await loadAuthConfig();
    const token = getToken();
    if (!token) {
        $authUser.value = null;
        return;
    }
    const ok = await applyValidate(token);
    if (!ok) {
        localStorage.removeItem(TOKEN_KEY);
        $authUser.value = null;
    }
}

export function authFetch(url: string, init: RequestInit = {}): Promise<Response> {
    const token = getToken();
    const headers = new Headers(init.headers);
    if (token) headers.set('Authorization', `Bearer ${token}`);
    return fetch(url, { ...init, headers });
}

export type LoginResult = 'success' | 'error' | 'rate_limited';

export async function login(email: string, password: string): Promise<LoginResult> {
    const res = await fetch(`/api/auth/login`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ email, password }),
    });
    if (res.status === 429) return 'rate_limited';
    if (!res.ok) return 'error';
    await applyLogin(res);
    return 'success';
}

// Redirects to the OIDC provider, which redirects back to /auth/callback
export function loginWithOidc() {
    window.location.href = '/api/auth/oidc/authorize';
}

// The Android app opens this link to collect a login that it started in the browser
const APP_LOGIN_URL = 'nl.plaatsoft.plaat2fa://oidc';

export type OidcLoginResult = { type: 'success' } | { type: 'app'; url: string } | { type: 'error' | 'rejected' };

export async function finishOidcLogin(params: OidcCallbackBody): Promise<OidcLoginResult> {
    const res = await fetch(`/api/auth/oidc/callback`, {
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
    localStorage.removeItem(TOKEN_KEY);
    $authUser.value = null;
    $currentSessionId.value = null;
}
