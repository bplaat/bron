/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Group, type GroupIndexResponse, type Report } from '../../src-gen/api.ts';
import { $authUser, authFetch } from './auth.service.ts';

async function sendName(
    url: string,
    method: string,
    name: string,
): Promise<{ data: Group | null; report: Report | null }> {
    const res = await authFetch(url, {
        method,
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name }),
    });
    if (!res.ok) return { data: null, report: await res.json().catch(() => ({})) };
    return { data: await res.json(), report: null };
}

export async function listGroups(): Promise<Group[]> {
    const res = await authFetch(`/api/users/${$authUser.value!.id}/groups`);
    if (!res.ok) return [];
    const { data }: GroupIndexResponse = await res.json();
    return data;
}

export function createGroup(name: string) {
    return sendName(`/api/users/${$authUser.value!.id}/groups`, 'POST', name);
}

export function renameGroup(id: string, name: string) {
    return sendName(`/api/groups/${id}`, 'PUT', name);
}

export async function deleteGroup(id: string): Promise<boolean> {
    const res = await authFetch(`/api/groups/${id}`, { method: 'DELETE' });
    return res.ok;
}

export async function reorderGroups(ids: string[]): Promise<boolean> {
    const res = await authFetch(`/api/users/${$authUser.value!.id}/groups/reorder`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ ids }),
    });
    return res.ok;
}
