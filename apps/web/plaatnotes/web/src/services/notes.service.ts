/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type Note, type NoteCreateBody, type NoteUpdateBody, type Pagination } from '../../src-gen/api.ts';
import { $authUser, authFetch } from './auth.service.ts';

export const $searchQuery = signal('');

const emptyPage = (page: number): { data: Note[]; pagination: Pagination } => ({
    data: [],
    pagination: { page, limit: 20, total: 0 },
});

function buildUrl(base: string, page: number, query?: string): string {
    const q = query ? `&q=${encodeURIComponent(query)}` : '';
    return `${base}?page=${page}${q}`;
}

export async function listNotes(
    page = 1,
    query?: string,
    signal?: AbortSignal,
): Promise<{ data: Note[]; pagination: Pagination }> {
    const userId = $authUser.value!.id;
    const res = await authFetch(buildUrl(`/api/users/${userId}/notes`, page, query), { signal });
    if (!res.ok) return emptyPage(page);
    return res.json();
}

export async function listPinnedNotes(
    page = 1,
    query?: string,
    signal?: AbortSignal,
): Promise<{ data: Note[]; pagination: Pagination }> {
    const userId = $authUser.value!.id;
    const res = await authFetch(buildUrl(`/api/users/${userId}/notes/pinned`, page, query), {
        signal,
    });
    if (!res.ok) return emptyPage(page);
    return res.json();
}

export async function listArchivedNotes(
    page = 1,
    query?: string,
    signal?: AbortSignal,
): Promise<{ data: Note[]; pagination: Pagination }> {
    const userId = $authUser.value!.id;
    const res = await authFetch(buildUrl(`/api/users/${userId}/notes/archived`, page, query), {
        signal,
    });
    if (!res.ok) return emptyPage(page);
    return res.json();
}

export async function listTrashedNotes(
    page = 1,
    query?: string,
    signal?: AbortSignal,
): Promise<{ data: Note[]; pagination: Pagination }> {
    const userId = $authUser.value!.id;
    const res = await authFetch(buildUrl(`/api/users/${userId}/notes/trashed`, page, query), {
        signal,
    });
    if (!res.ok) return emptyPage(page);
    return res.json();
}

export async function createNote(params: NoteCreateBody): Promise<Note | null> {
    const userId = $authUser.value!.id;
    const body: Record<string, any> = { body: params.body };
    if (params.title) body.title = params.title;
    if (params.color) body.color = params.color;
    if (params.isPinned !== undefined) body.isPinned = params.isPinned;
    const res = await authFetch(`/api/users/${userId}/notes`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
    });
    if (!res.ok) return null;
    return res.json();
}

export async function fetchNote(id: string): Promise<Note | null> {
    const res = await authFetch(`/api/notes/${id}`);
    if (!res.ok) return null;
    return res.json();
}

// Sorts notes like the server: by position, then the last updated first
export function sortNotes(notes: Note[]): Note[] {
    return notes.slice().sort((a, b) => a.position - b.position || b.updatedAt.localeCompare(a.updatedAt));
}

export async function updateNote(note: Note, params: Partial<NoteUpdateBody>): Promise<Note | null> {
    const title = params.title !== undefined ? params.title : note.title;
    const body: Record<string, any> = {
        body: params.body ?? note.body,
        color: params.color ?? note.color,
        isPinned: params.isPinned ?? note.isPinned,
        isArchived: params.isArchived ?? note.isArchived,
        isTrashed: params.isTrashed ?? note.isTrashed,
    };
    if (title) body.title = title;
    const res = await authFetch(`/api/notes/${note.id}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
    });
    if (!res.ok) return null;
    return res.json();
}

export async function deleteNote(id: string): Promise<boolean> {
    const res = await authFetch(`/api/notes/${id}`, { method: 'DELETE' });
    return res.ok;
}

export async function clearTrashedNotes(): Promise<boolean> {
    const userId = $authUser.value!.id;
    const res = await authFetch(`/api/users/${userId}/notes/trashed/clear`, { method: 'DELETE' });
    return res.ok;
}

export async function reorderNotes(ids: string[], endpoint: string): Promise<void> {
    const userId = $authUser.value!.id;
    const res = await authFetch(`/api/users/${userId}${endpoint}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ ids }),
    });
    if (!res.ok) throw new Error('reorder failed');
}
