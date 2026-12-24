/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect } from '@playwright/test';
import { createPlaylist, longestAlbum, pickFromMenu, test, trackRows } from './helpers.ts';

test.describe('Playlists', () => {
    test('creates, renames and deletes a playlist', async ({ page }) => {
        await page.goto('/playlists');
        await page.getByRole('main').getByRole('button', { name: 'Create playlist' }).click();
        await page.getByLabel('Name', { exact: true }).fill('My mix');
        await page.getByRole('button', { name: 'Create', exact: true }).click();
        await expect(page.getByRole('heading', { level: 1, name: 'My mix' })).toBeVisible();
        await expect(page.getByText('This playlist is empty')).toBeVisible();

        await page.getByRole('button', { name: 'More options' }).click();
        await page.getByRole('menuitem', { name: 'Edit playlist' }).click();
        await page.getByLabel('Name', { exact: true }).fill('Our mix');
        await page.getByRole('checkbox').check();
        await page.getByRole('button', { name: 'Save', exact: true }).click();
        await expect(page.getByRole('heading', { level: 1, name: 'Our mix' })).toBeVisible();
        await expect(page.getByRole('main').getByText('Public', { exact: true })).toBeVisible();
        await expect(page.getByRole('navigation').getByRole('link', { name: 'Our mix' })).toBeVisible();

        await page.getByRole('button', { name: 'More options' }).click();
        await page.getByRole('menuitem', { name: 'Delete playlist' }).click();
        await page.getByRole('button', { name: 'Delete', exact: true }).click();
        await expect(page).toHaveURL(/\/playlists$/);
        await expect(page.getByRole('link', { name: 'Our mix' })).toHaveCount(0);
    });

    test('adds and removes a track', async ({ page, request, user }) => {
        const { album, tracks } = await longestAlbum(request, user);
        const playlist = await createPlaylist(request, user, 'Adding', []);
        await page.goto(`/albums/${album.id}`);
        await pickFromMenu(trackRows(page).nth(1), 'Add to playlist');
        await page
            .getByRole('dialog')
            .getByRole('button', { name: /^Adding/ })
            .click();
        await expect(page.getByText('Added to Adding')).toBeVisible();

        await page.goto(`/playlists/${playlist.id}`);
        await expect(trackRows(page)).toHaveCount(1);
        await expect(trackRows(page)).toContainText(tracks[1].title);
        await pickFromMenu(trackRows(page), 'Remove from playlist');
        await expect(page.getByText('This playlist is empty')).toBeVisible();
    });

    test('moves tracks with the keyboard and by dragging', async ({ page, request, user }) => {
        const tracks = (await longestAlbum(request, user)).tracks.slice(0, 3);
        const playlist = await createPlaylist(request, user, 'Moving', tracks);
        const [a, b, c] = tracks.map((track) => track.title);
        const isSaved = () =>
            page.waitForResponse((res) => res.request().method() === 'PUT' && res.url().includes(playlist.id));
        await page.goto(`/playlists/${playlist.id}`);
        const titles = page.locator('.track-body .track-title strong');
        await expect(titles).toHaveText([a, b, c]);

        let saved = isSaved();
        await trackRows(page).first().getByRole('button', { name: /^Move/ }).press('ArrowDown');
        await expect(titles).toHaveText([b, a, c]);
        await expect(trackRows(page).nth(1).getByRole('button', { name: /^Move/ })).toBeFocused();
        await saved;

        saved = isSaved();
        await trackRows(page).nth(2).getByRole('button', { name: /^Move/ }).hover();
        await page.mouse.down();
        await trackRows(page).first().hover();
        await page.mouse.up();
        await expect(titles).toHaveText([c, b, a]);
        await saved;
        await page.reload();
        await expect(titles).toHaveText([c, b, a]);
    });
});
