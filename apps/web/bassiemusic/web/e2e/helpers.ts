/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { type APIRequestContext, expect, type Locator, type Page, test as base } from '@playwright/test';
import { type Album, type AlbumResponse, type Playlist, type Track } from '../src-gen/api.ts';

export const ADMIN_STATE = path.join(import.meta.dirname, '../playwright/.auth/admin.json');
export const PASSWORD = 'Test1234!';

interface State {
    origins: { origin: string; localStorage: { name: string; value: string }[] }[];
}

export interface TestUser {
    id: string;
    email: string;
    token: string;
}

// Gives every test a user of its own, so the queue, likes and playlists of tests do not mix
export const test = base.extend<{ user: TestUser }>({
    user: async ({ playwright, baseURL }, use) => {
        const state: State = JSON.parse(await readFile(ADMIN_STATE, 'utf8'));
        const adminToken = state.origins[0].localStorage.find(({ name }) => name === 'token')!.value;
        const request = await playwright.request.newContext({ baseURL, extraHTTPHeaders: authHeaders(adminToken) });
        const email = `e2e-${crypto.randomUUID()}@example.com`;
        const user = await getJson<{ id: string }>(
            request.post('/api/users', {
                data: { firstName: 'Test', lastName: 'User', email, password: PASSWORD, role: 'normal' },
            }),
        );
        const { token } = await getJson<{ token: string }>(request.post(`/api/users/${user.id}/login`));
        await use({ id: user.id, email, token });
        await request.delete(`/api/users/${user.id}`);
        await request.dispose();
    },
    storageState: async ({ user, baseURL }, use) => {
        await use(signedIn(user, baseURL!));
    },
});

// The storage of a new browser that a user is logged in to
export function signedIn(user: TestUser, baseURL: string) {
    const localStorage = [{ name: 'token', value: user.token }];
    return { cookies: [], origins: [{ origin: new URL(baseURL).origin, localStorage }] };
}

const authHeaders = (token: string) => ({ Authorization: `Bearer ${token}` });

async function getJson<T>(response: Promise<{ ok(): boolean; status(): number; url(): string; json(): Promise<T> }>) {
    const res = await response;
    expect(res.ok(), `${res.status()} ${res.url()}`).toBe(true);
    return res.json();
}

export function api<T>(request: APIRequestContext, user: TestUser, url: string, data?: unknown): Promise<T> {
    const headers = authHeaders(user.token);
    return getJson<T>(data ? request.post(url, { headers, data }) : request.get(url, { headers }));
}

export async function login(page: Page, email: string, password: string) {
    await page.goto('/');
    await page.getByLabel('Email').fill(email);
    await page.getByLabel('Password').fill(password);
    await page.getByRole('button', { name: 'Log in', exact: true }).click();
}

// The album with the most tracks that can be played
export async function longestAlbum(request: APIRequestContext, user: TestUser): Promise<AlbumResponse> {
    const { data } = await api<{ data: Album[] }>(request, user, '/api/albums?limit=50');
    const playable = (album: Album) => album.trackCount - album.catalogTrackCount;
    const album = data.reduce((a, b) => (playable(b) > playable(a) ? b : a));
    return api<AlbumResponse>(request, user, `/api/albums/${album.id}`);
}

export async function createPlaylist(request: APIRequestContext, user: TestUser, name: string, tracks: Track[]) {
    const trackIds = tracks.map((track) => track.id);
    return api<Playlist>(request, user, '/api/playlists', { name, public: false, trackIds });
}

export const player = (page: Page) => page.getByRole('region', { name: 'Player' });

// The rows with a track, without the head and discs
export const trackRows = (page: Page) => page.getByRole('row').filter({ has: page.getByRole('button') });

// Opens the menu of a track, to pick an item
export async function pickFromMenu(row: Locator, item: string) {
    await row.getByRole('button', { name: 'Options' }).click();
    await row.page().getByRole('menuitem', { name: item, exact: true }).click();
}
