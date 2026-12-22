/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    type App,
    type AppBody,
    type AppSecretResponse,
    type EventIndexResponse,
    type Group,
    type GroupBody,
    type User,
    type UserBody,
} from '../../src-gen/api.ts';
import { apiFetch, apiJson } from './api.ts';

async function list<T>(url: string): Promise<T[]> {
    const res = await apiFetch(url);
    return res.ok ? res.json() : [];
}

async function remove(url: string): Promise<boolean> {
    return (await apiFetch(url, { method: 'DELETE' })).ok;
}

// Users
export const listUsers = () => list<User>('/api/admin/users');
export const createUser = (body: UserBody) => apiJson<User>('/api/admin/users', 'POST', body);
export const updateUser = (id: string, body: UserBody) => apiJson<User>(`/api/admin/users/${id}`, 'PUT', body);
export const deleteUser = (id: string) => remove(`/api/admin/users/${id}`);
export const resetUserMfa = (id: string) => remove(`/api/admin/users/${id}/mfa`);

// Groups
export const listGroups = () => list<Group>('/api/admin/groups');
export const createGroup = (body: GroupBody) => apiJson<Group>('/api/admin/groups', 'POST', body);
export const updateGroup = (id: string, body: GroupBody) => apiJson<Group>(`/api/admin/groups/${id}`, 'PUT', body);
export const deleteGroup = (id: string) => remove(`/api/admin/groups/${id}`);

// Apps
export const listApps = () => list<App>('/api/admin/apps');
export const createApp = (body: AppBody) => apiJson<AppSecretResponse>('/api/admin/apps', 'POST', body);
export const updateApp = (id: string, body: AppBody) =>
    apiJson<AppSecretResponse>(`/api/admin/apps/${id}`, 'PUT', body);
export const deleteApp = (id: string) => remove(`/api/admin/apps/${id}`);
export const regenerateAppSecret = (id: string) => apiJson<AppSecretResponse>(`/api/admin/apps/${id}/secret`, 'POST');
export const setAppIcon = (id: string, icon: string | undefined) =>
    apiJson<App>(`/api/admin/apps/${id}/icon`, 'PUT', { icon });

// Events
export async function listEvents(page = 1, _query?: string, signal?: AbortSignal): Promise<EventIndexResponse> {
    const res = await apiFetch(`/api/admin/events?page=${page}`, { signal });
    if (!res.ok) return { data: [], pagination: { page, limit: 50, total: 0 } };
    return res.json();
}
