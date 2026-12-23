/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import {
    type Account,
    type AccountBatchCreateResponse,
    type AccountCreateBody,
    type AccountIndexResponse,
    type AccountOtpResponse,
    type ImportParseResponse,
    type Report,
} from '../../src-gen/api.ts';
import { $authUser, authFetch } from './auth.service.ts';

export const $searchQuery = signal('');
export const $hideCodes = signal(localStorage.getItem('hide_codes') === 'true');

export function toggleHideCodes() {
    $hideCodes.value = !$hideCodes.value;
    localStorage.setItem('hide_codes', String($hideCodes.value));
}

function userUrl(path: string): string {
    return `/api/users/${$authUser.value!.id}${path}`;
}

async function sendJson<T>(
    url: string,
    method: string,
    body: unknown,
): Promise<{ data: T | null; report: Report | null }> {
    const res = await authFetch(url, {
        method,
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
    });
    if (!res.ok) return { data: null, report: await res.json().catch(() => ({})) };
    return { data: await res.json(), report: null };
}

export async function listAccounts(): Promise<Account[] | null> {
    const res = await authFetch(userUrl('/accounts'));
    if (!res.ok) return null;
    const { data }: AccountIndexResponse = await res.json();
    return data;
}

export async function getAccount(id: string): Promise<Account | null> {
    const res = await authFetch(`/api/accounts/${id}`);
    return res.ok ? res.json() : null;
}

export function createAccount(body: AccountCreateBody) {
    return sendJson<Account>(userUrl('/accounts'), 'POST', body);
}

export function updateAccount(id: string, body: AccountCreateBody) {
    return sendJson<Account>(`/api/accounts/${id}`, 'PUT', body);
}

export async function deleteAccount(id: string): Promise<boolean> {
    const res = await authFetch(`/api/accounts/${id}`, { method: 'DELETE' });
    return res.ok;
}

export async function reorderAccounts(ids: string[]): Promise<boolean> {
    const res = await authFetch(userUrl('/accounts/reorder'), {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ ids }),
    });
    return res.ok;
}

// Let the server generate a code, for HOTP accounts this uses the next counter value
export async function fetchOtp(id: string): Promise<AccountOtpResponse | null> {
    const res = await authFetch(`/api/accounts/${id}/otp`, { method: 'POST' });
    return res.ok ? res.json() : null;
}

export function parseImport(content: string) {
    return sendJson<ImportParseResponse>('/api/imports/parse', 'POST', { content });
}

export function batchCreateAccounts(accounts: AccountCreateBody[]) {
    return sendJson<AccountBatchCreateResponse>(userUrl('/accounts/batch'), 'POST', { accounts });
}

// Download an export with the auth token, a plain link can't send it
export async function downloadExport(format: '2fauth' | 'otpauth'): Promise<boolean> {
    const res = await authFetch(userUrl(`/exports/${format}`));
    if (!res.ok) return false;
    const link = document.createElement('a');
    link.href = URL.createObjectURL(await res.blob());
    link.download = format === '2fauth' ? 'plaat2fa-export.json' : 'plaat2fa-export.txt';
    link.click();
    URL.revokeObjectURL(link.href);
    return true;
}
