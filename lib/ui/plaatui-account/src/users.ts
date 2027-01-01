/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { $authUser, apiFetch, apiJson } from './auth.ts';
import { type Pagination, type Session, type User, type UserBody, type UserUpdateBody } from './types.ts';

// A page of a list, empty when it can't load
async function listPage<T>(
    url: string,
    page: number,
    signal?: AbortSignal,
): Promise<{ data: T[]; pagination: Pagination }> {
    const res = await apiFetch(`${url}?page=${page}`, { signal });
    if (!res.ok) return { data: [], pagination: { page, limit: 20, total: 0 } };
    return res.json();
}

export function listUsers(page = 1, _query?: string, signal?: AbortSignal) {
    return listPage<User>('/api/users', page, signal);
}

export function createUser(body: UserBody) {
    return apiJson<User>('/api/users', 'POST', body);
}

export function updateUser(id: string, body: UserUpdateBody) {
    return apiJson<User>(`/api/users/${id}`, 'PUT', body);
}

export async function deleteUser(id: string): Promise<boolean> {
    return (await apiFetch(`/api/users/${id}`, { method: 'DELETE' })).ok;
}

export function changePassword(id: string, oldPassword: string, newPassword: string) {
    return apiJson<void>(`/api/users/${id}/change-password`, 'POST', { oldPassword, newPassword });
}

export function listSessions(page = 1, _query?: string, signal?: AbortSignal) {
    return listPage<Session>(`/api/users/${$authUser.value!.id}/sessions`, page, signal);
}

export async function revokeSession(id: string): Promise<boolean> {
    return (await apiFetch(`/api/sessions/${id}`, { method: 'DELETE' })).ok;
}
