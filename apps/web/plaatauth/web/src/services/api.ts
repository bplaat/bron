/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { fetchResponse, showToast } from 'plaatui';
import { type Report } from '../../src-gen/api.ts';
import { $authUser } from './auth.service.ts';
import { t } from './i18n.service.ts';

export type Result<T> = { data: T; report: null } | { data: null; report: Report };

// Every API request carries the CSRF header, the session itself is an HttpOnly cookie
export async function apiFetch(url: string, init: RequestInit & { json?: unknown } = {}): Promise<Response> {
    const { json, ...rest } = init;
    const headers = new Headers(rest.headers);
    headers.set('X-Requested-With', 'PlaatAuth');
    if (json !== undefined) headers.set('Content-Type', 'application/json');
    const res = await fetchResponse(url, {
        ...rest,
        headers,
        credentials: 'same-origin',
        body: json !== undefined ? JSON.stringify(json) : rest.body,
    });
    // The session has ended, go back to the login page. Auth requests handle it themselves
    if (res.status === 401 && !url.startsWith('/api/auth/')) $authUser.value = null;
    // Lists stay empty when they can't load, so tell why
    if (res.status >= 500 && !rest.method) showToast(t('app.load_error'), { error: true });
    return res;
}

// A JSON request whose 400 response is a validation report, other errors give an empty report
export async function apiJson<T>(url: string, method: string, json?: unknown): Promise<Result<T>> {
    const res = await apiFetch(url, { method, json });
    if (!res.ok) return { data: null, report: res.status === 400 ? await res.json().catch(() => ({})) : {} };
    return { data: res.status === 204 ? (undefined as T) : await res.json(), report: null };
}
