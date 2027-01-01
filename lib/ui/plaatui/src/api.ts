/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { showToast } from './components/toast.tsx';
import { fetchResponse } from './utils.ts';

// The validation errors of a server by field, errors are codes with an optional value like `length_max:128`
export type Report = Record<string, string[]>;

export type Result<T> = { data: T; report: null } | { data: null; report: Report };

// Header the web apps send with every API request. Other sites can't send it, so the server only
// accepts changing requests with the session cookie when it is there
export const CSRF_HEADER = 'X-Requested-With';

export interface ApiOptions {
    // Value of the CSRF header
    csrf: string;
    // Called when the session has ended
    onUnauthorized: () => void;
    // The message shown when a list can't load
    loadErrorMessage: () => string;
}

// Fetch functions for the API of an app whose session is an HttpOnly cookie
export function createApi({ csrf, onUnauthorized, loadErrorMessage }: ApiOptions) {
    async function apiFetch(url: string, init: RequestInit & { json?: unknown } = {}): Promise<Response> {
        const { json, ...rest } = init;
        const headers = new Headers(rest.headers);
        headers.set(CSRF_HEADER, csrf);
        if (json !== undefined) headers.set('Content-Type', 'application/json');
        const res = await fetchResponse(url, {
            ...rest,
            headers,
            credentials: 'same-origin',
            body: json !== undefined ? JSON.stringify(json) : rest.body,
        });
        // The session has ended, go back to the login page. Auth requests handle it themselves
        if (res.status === 401 && !url.startsWith('/api/auth/')) onUnauthorized();
        // Lists stay empty when they can't load, so tell why
        if (res.status >= 500 && !rest.method) showToast(loadErrorMessage(), { error: true });
        return res;
    }

    // A JSON request whose 400 response is a validation report, other errors give an empty report
    async function apiJson<T>(url: string, method: string, json?: unknown): Promise<Result<T>> {
        const res = await apiFetch(url, { method, json });
        if (!res.ok) return { data: null, report: res.status === 400 ? await res.json().catch(() => ({})) : {} };
        return { data: res.status === 204 ? (undefined as T) : await res.json(), report: null };
    }

    return { apiFetch, apiJson };
}
