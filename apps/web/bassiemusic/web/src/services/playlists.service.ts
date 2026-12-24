/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type Playlist, type PlaylistBody, type PlaylistIndexResponse } from '../../src-gen/api.ts';
import { getJson, request, type Result, sendJson } from './api.service.ts';
import { t } from './i18n.service.ts';
import { $authUser } from './session.service.ts';
import { showToast } from './toast.service.ts';

// The playlists of the user, last changed first
export const $playlists = signal<Playlist[]>([]);

export async function loadPlaylists() {
    const user = $authUser.value;
    if (!user) return;
    // Only used in menus, so nothing is shown when they can not load
    const response = await getJson<PlaylistIndexResponse>('/api/playlists?limit=500').catch(() => null);
    if (!response) return;
    $playlists.value = response.data
        .filter((playlist) => playlist.userId === user.id)
        .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
}

export async function savePlaylist(id: string | null, body: PlaylistBody): Promise<Result<Playlist>> {
    const result = await sendJson<Playlist>(id ? `/api/playlists/${id}` : '/api/playlists', id ? 'PUT' : 'POST', body);
    if (result.data) void loadPlaylists();
    return result;
}

export async function deletePlaylist(id: string): Promise<boolean> {
    const res = await request(`/api/playlists/${id}`, { method: 'DELETE' });
    if (res.ok) $playlists.value = $playlists.value.filter((playlist) => playlist.id !== id);
    else showToast(t('app.save_error'), { error: true });
    return res.ok;
}

export async function addToPlaylist(playlist: Playlist, trackIds: string[]): Promise<boolean> {
    const { data } = await sendJson<Playlist>(`/api/playlists/${playlist.id}/tracks`, 'POST', { trackIds });
    showToast(data ? t('playlist.added', playlist.name) : t('app.save_error'), { error: !data });
    if (data) void loadPlaylists();
    return data !== null;
}
