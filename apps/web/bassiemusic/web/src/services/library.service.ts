/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type ItemType, type Track, type TrackIndexResponse } from '../../src-gen/api.ts';
import { getJson, request, withQuery } from './api.service.ts';
import { t } from './i18n.service.ts';
import { $authUser } from './session.service.ts';
import { showToast } from './toast.service.ts';

export type LikeType = Exclude<ItemType, 'library'>;

// Likes that were changed on this page, so every place that shows an item shows the same
const $likes = signal<ReadonlyMap<string, boolean>>(new Map());

export function isLiked(item: { id: string; liked: boolean }): boolean {
    return $likes.value.get(item.id) ?? item.liked;
}

// Forgets the likes of the user after logging out
export function resetLikes() {
    $likes.value = new Map();
}

export async function toggleLike(itemType: LikeType, item: { id: string; liked: boolean }) {
    const liked = !isLiked(item);
    const setLiked = (liked: boolean) => ($likes.value = new Map($likes.value).set(item.id, liked));
    setLiked(liked);
    const res = await request(`/api/users/${$authUser.value!.id}/likes`, {
        method: 'PUT',
        body: { itemType, itemId: item.id, liked },
    });
    if (res.ok) return;
    setLiked(!liked);
    showToast(t('app.save_error'), { error: true });
}

// The most tracks that are put in the queue at once, as it is saved completely every time
const MAX_QUEUED_TRACKS = 1000;
const PAGE_LIMIT = 500;
const RANDOM_PAGE_LIMIT = 50;

export type TrackFilter = Record<string, string | boolean | undefined>;

async function getTracks(filter: TrackFilter, page: number, limit: number): Promise<TrackIndexResponse> {
    return getJson(withQuery('/api/tracks', { ...filter, page, limit }));
}

// Tracks of a list from an index
export async function collectTracks(filter: TrackFilter, from = 0): Promise<Track[]> {
    const firstPage = Math.floor(from / PAGE_LIMIT);
    const tracks: Track[] = [];
    for (let page = firstPage; tracks.length < (from % PAGE_LIMIT) + MAX_QUEUED_TRACKS; page++) {
        const { data, pagination } = await getTracks(filter, page + 1, PAGE_LIMIT);
        tracks.push(...data);
        if ((page + 1) * PAGE_LIMIT >= pagination.total) break;
    }
    return tracks.slice(from % PAGE_LIMIT, (from % PAGE_LIMIT) + MAX_QUEUED_TRACKS);
}

// Random tracks of a list, from random pages when the list is too long to get completely
export async function collectRandomTracks(filter: TrackFilter, total: number): Promise<Track[]> {
    if (total <= MAX_QUEUED_TRACKS) return collectTracks(filter);
    const pages = new Set<number>();
    while (pages.size < MAX_QUEUED_TRACKS / RANDOM_PAGE_LIMIT) {
        pages.add(1 + Math.floor((Math.random() * total) / RANDOM_PAGE_LIMIT));
    }
    const responses = await Promise.all([...pages].map((page) => getTracks(filter, page, RANDOM_PAGE_LIMIT)));
    return responses.flatMap(({ data }) => data);
}
