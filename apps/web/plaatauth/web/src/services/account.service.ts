/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    type AccountUpdateBody,
    type ConnectedApp,
    type LauncherApp,
    type MfaSetupResponse,
    type RecoveryCodesResponse,
    type Session,
    type User,
} from '../../src-gen/api.ts';
import { apiFetch, apiJson } from './api.ts';

export function updateAccount(body: AccountUpdateBody) {
    return apiJson<User>('/api/account', 'PUT', body);
}

export type VerificationResult = 'sent' | 'too_soon' | 'error';

export async function sendVerificationEmail(): Promise<VerificationResult> {
    const res = await apiFetch('/api/account/verify-email', { method: 'POST' });
    if (res.ok) return 'sent';
    return res.status === 429 ? 'too_soon' : 'error';
}

export function changePassword(currentPassword: string, newPassword: string) {
    return apiJson<void>('/api/account/change-password', 'POST', { currentPassword, newPassword });
}

export function setupMfa(password: string) {
    return apiJson<MfaSetupResponse>('/api/account/mfa/setup', 'POST', { password });
}

export function enableMfa(code: string) {
    return apiJson<RecoveryCodesResponse>('/api/account/mfa/enable', 'POST', { code });
}

export function disableMfa(password: string) {
    return apiJson<void>('/api/account/mfa/disable', 'POST', { password });
}

export function newRecoveryCodes(password: string) {
    return apiJson<RecoveryCodesResponse>('/api/account/mfa/recovery-codes', 'POST', { password });
}

export async function listSessions(): Promise<Session[]> {
    const res = await apiFetch('/api/account/sessions');
    return res.ok ? res.json() : [];
}

export async function revokeSession(id: string): Promise<boolean> {
    return (await apiFetch(`/api/account/sessions/${id}`, { method: 'DELETE' })).ok;
}

export async function listConnectedApps(): Promise<ConnectedApp[]> {
    const res = await apiFetch('/api/account/apps');
    return res.ok ? res.json() : [];
}

export async function revokeConnectedApp(id: string): Promise<boolean> {
    return (await apiFetch(`/api/account/apps/${id}`, { method: 'DELETE' })).ok;
}

export async function listLauncherApps(): Promise<LauncherApp[]> {
    const res = await apiFetch('/api/apps');
    return res.ok ? res.json() : [];
}
