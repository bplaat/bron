/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect } from '@playwright/test';
import { type Album, type Artist } from '../src-gen/api.ts';
import { api, longestAlbum, PASSWORD, pickFromMenu, test, trackRows } from './helpers.ts';

test.describe('Library', () => {
    test('home shows the recently added albums', async ({ page }) => {
        await page.goto('/');
        await expect(page.getByRole('heading', { name: 'Home', level: 1 })).toBeVisible();
        await expect(page.getByRole('heading', { name: 'Recently added albums' })).toBeVisible();
        await expect(page.getByRole('article').first()).toBeVisible();
    });

    test('opens an album from the grid and its artist', async ({ page, request, user }) => {
        const { album, tracks } = await longestAlbum(request, user);
        await page.goto(`/albums?q=${encodeURIComponent(album.title)}`);
        await page.getByRole('main').getByRole('link', { name: album.title, exact: true }).first().click();
        await expect(page.getByRole('heading', { level: 1, name: album.title })).toBeVisible();
        await expect(trackRows(page)).toHaveCount(Math.min(tracks.length, await trackRows(page).count()));
        await page.getByRole('link', { name: album.artists[0].name }).first().click();
        await expect(page.getByRole('heading', { level: 1, name: album.artists[0].name })).toBeVisible();
        await page.getByRole('button', { name: 'Back' }).click();
        await expect(page.getByRole('heading', { level: 1, name: album.title })).toBeVisible();
    });

    test('keeps the sort in the url', async ({ page, request, user }) => {
        const { data } = await api<{ data: Artist[] }>(request, user, '/api/artists?sort=name_desc');
        await page.goto('/artists');
        await page.getByRole('button', { name: 'Name (A - Z)' }).click();
        await page.getByRole('menuitemradio', { name: 'Name (Z - A)' }).click();
        await expect(page).toHaveURL(/sort=name_desc/);
        await expect(page.getByRole('article').first()).toContainText(data[0].name);
        await page.reload();
        await expect(page.getByRole('button', { name: 'Name (Z - A)' })).toBeVisible();
    });

    test('shows all tracks', async ({ page, request, user }) => {
        const { pagination } = await api<{ pagination: { total: number } }>(request, user, '/api/tracks');
        await page.goto('/tracks');
        await expect(page.getByRole('table', { name: 'Tracks' })).toHaveAttribute(
            'aria-rowcount',
            `${pagination.total + 1}`,
        );
        await expect(trackRows(page).first()).toBeVisible();
    });

    test('opens a genre', async ({ page, request, user }) => {
        const { data } = await api<{ data: { name: string; albumCount: number }[] }>(request, user, '/api/genres');
        await page.goto('/genres');
        await page.getByRole('main').getByRole('link').filter({ hasText: data[0].name }).first().click();
        await expect(page.getByRole('heading', { level: 1, name: data[0].name })).toBeVisible();
        await expect(page.getByRole('article')).toHaveCount(data[0].albumCount);
        await page.getByRole('link', { name: 'Tracks' }).last().click();
        await expect(trackRows(page).first()).toBeVisible();
    });

    test('searches while typing', async ({ page, request, user }) => {
        const { album } = await longestAlbum(request, user);
        await page.goto('/');
        await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
        await page.keyboard.press('/');
        await page.getByRole('searchbox').pressSequentially(album.title);
        await expect(page).toHaveURL(/\/search\?q=/);
        await expect(page.getByRole('heading', { name: 'Albums' })).toBeVisible();
        await expect(page.getByRole('main').getByRole('link', { name: album.title }).first()).toBeVisible();
        await page.getByRole('searchbox').fill('nothing has this name');
        await expect(page.getByText('Nothing found for "nothing has this name"')).toBeVisible();
    });

    test('likes a track', async ({ page, request, user }) => {
        const { album, tracks } = await longestAlbum(request, user);
        await page.goto(`/albums/${album.id}`);
        const likes = page.waitForResponse(/\/likes$/);
        await trackRows(page).first().getByRole('button', { name: 'Like', exact: true }).click();
        expect((await likes).ok()).toBe(true);
        await page.getByRole('link', { name: 'Liked' }).click();
        await expect(trackRows(page)).toHaveCount(1);
        await expect(trackRows(page)).toContainText(tracks[0].title);
        await trackRows(page).getByRole('button', { name: 'Remove like' }).click();
        await page.reload();
        await expect(page.getByText("You haven't liked anything here yet")).toBeVisible();
    });

    test('forgets the likes on the page after logging out', async ({ page, request, user }) => {
        const { album } = await longestAlbum(request, user);
        await page.goto(`/albums/${album.id}`);
        const likes = page.waitForResponse(/\/likes$/);
        const track = trackRows(page).first();
        await track.getByRole('button', { name: 'Like', exact: true }).click();
        const res = await likes;
        const body = { ...res.request().postDataJSON(), liked: false };
        // Another device removes the like
        const headers = { Authorization: `Bearer ${user.token}` };
        expect((await request.put(res.url(), { headers, data: body })).ok()).toBe(true);
        await page.getByRole('button', { name: 'Log out' }).click();
        await page.getByLabel('Email').fill(user.email);
        await page.getByLabel('Password').fill(PASSWORD);
        await page.getByRole('button', { name: 'Log in', exact: true }).click();
        await expect(page.getByRole('button', { name: 'Log out' })).toBeVisible();
        await expect(track.getByRole('button', { name: 'Like', exact: true })).toBeVisible();
    });

    test('shows the details of a track', async ({ page, request, user }) => {
        const { album, tracks } = await longestAlbum(request, user);
        await page.goto(`/albums/${album.id}`);
        await pickFromMenu(trackRows(page).first(), 'Details');
        const dialog = page.getByRole('dialog', { name: tracks[0].title });
        await expect(dialog).toContainText(album.artist);
        await expect(dialog).toContainText('MP3');
        await page.keyboard.press('Escape');
        await expect(page.getByRole('dialog')).toHaveCount(0);
    });

    test('downloads the original file', async ({ page, request, user }) => {
        const { album } = await longestAlbum(request, user);
        await page.goto(`/albums/${album.id}`);
        const download = page.waitForEvent('download');
        await pickFromMenu(trackRows(page).first(), 'Download file');
        expect((await download).suggestedFilename()).toMatch(/\.(mp3|m4a|ogg|opus)$/);
    });

    test('shows the catalog tracks without a file', async ({ page, request, user }) => {
        const { data } = await api<{ data: Album[] }>(request, user, '/api/albums?q=Daybreak');
        await page.goto(`/albums/${data[0].id}`);
        await expect(page.getByRole('heading', { level: 1, name: 'Daybreak' })).toBeVisible();
        await expect(page.getByText('0 of 2 tracks in your library')).toBeVisible();
        await expect(trackRows(page)).toHaveCount(2);
        const row = trackRows(page).first();
        await expect(row).toContainText('Not in library');
        await expect(row.getByRole('button', { name: 'Play Daybreak' })).toBeDisabled();
        await pickFromMenu(row, 'Details');
        await expect(page.getByRole('dialog', { name: 'Daybreak' })).toContainText('Only known from Deezer or Spotify');

        // An album with some catalog tracks plays the others
        const { data: albums } = await api<{ data: Album[] }>(request, user, '/api/albums?q=Midnight%20Radio');
        await page.goto(`/albums/${albums[0].id}`);
        await expect(page.getByText('5 of 6 tracks in your library')).toBeVisible();
    });

    test('shows a message for pages that do not exist', async ({ page }) => {
        await page.goto('/nope');
        await expect(page.getByText("This page doesn't exist")).toBeVisible();
        await page.goto('/albums/00000000-0000-0000-0000-000000000000');
        await expect(page.getByText("This page doesn't exist")).toBeVisible();
    });
});
