/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Report } from '../../src-gen/api.ts';

export type Result<T> = { data: T; report: null } | { data: null; report: Report | null };

// Every API request carries the CSRF header, the session itself is an HttpOnly cookie
export function apiFetch(url: string, init: RequestInit & { json?: unknown } = {}): Promise<Response> {
    const { json, ...rest } = init;
    const headers = new Headers(rest.headers);
    headers.set('X-Requested-With', 'PlaatAuth');
    if (json !== undefined) headers.set('Content-Type', 'application/json');
    return fetch(url, {
        ...rest,
        headers,
        credentials: 'same-origin',
        body: json !== undefined ? JSON.stringify(json) : rest.body,
    });
}

// A JSON request whose 400 response is a validation report
export async function apiJson<T>(url: string, method: string, json?: unknown): Promise<Result<T>> {
    const res = await apiFetch(url, { method, json });
    if (!res.ok) return { data: null, report: res.status === 400 ? await res.json().catch(() => null) : null };
    return { data: res.status === 204 ? (undefined as T) : await res.json(), report: null };
}
