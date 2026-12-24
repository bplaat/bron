/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Report } from '../../src-gen/api.ts';
import { clearSession, getToken } from './session.service.ts';

export class ApiError extends Error {
    status: number;

    constructor(status: number) {
        super(`Request failed with status ${status}`);
        this.status = status;
    }
}

type RequestOptions = { method?: string; body?: unknown; signal?: AbortSignal; keepalive?: boolean };

// Like fetch with the session token and a JSON body. A failed connection gives a 503 response, so callers
// only have to handle responses
export async function request(url: string, { body, ...init }: RequestOptions = {}): Promise<Response> {
    const token = getToken();
    const headers = new Headers();
    if (token) headers.set('Authorization', `Bearer ${token}`);
    if (body !== undefined) headers.set('Content-Type', 'application/json');
    let res: Response;
    try {
        res = await fetch(url, { ...init, headers, body: body === undefined ? undefined : JSON.stringify(body) });
    } catch (err) {
        if (init.signal?.aborted) throw err;
        return new Response(null, { status: 503 });
    }
    // The session has ended, go back to the login page
    if (res.status === 401 && token && token === getToken()) clearSession();
    return res;
}

export async function getJson<T>(url: string, signal?: AbortSignal): Promise<T> {
    const res = await request(url, { signal });
    if (!res.ok) throw new ApiError(res.status);
    return await res.json();
}

export type Result<T> = { data: T; report: null } | { data: null; report: Report };

// Sends a form, which gives the answer or the validation errors
export async function sendJson<T>(url: string, method: string, body: unknown): Promise<Result<T>> {
    const res = await request(url, { method, body });
    if (!res.ok) return { data: null, report: await res.json().catch(() => ({})) };
    return { data: res.status === 204 ? (true as T) : await res.json(), report: null };
}

export function withQuery(path: string, params: Record<string, string | number | boolean | null | undefined>): string {
    const query = new URLSearchParams();
    for (const [key, value] of Object.entries(params)) {
        if (value !== undefined && value !== null && value !== '') query.set(key, `${value}`);
    }
    return query.size > 0 ? `${path}?${query}` : path;
}
