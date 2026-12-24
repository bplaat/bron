/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect } from '@playwright/test';
import { longestAlbum, player, test, trackRows } from './helpers.ts';

test.describe('Phone', () => {
    test('opens the menu to go to a page', async ({ page }) => {
        await page.goto('/');
        await expect(page.getByRole('link', { name: 'Albums' })).toBeHidden();
        await page.getByRole('button', { name: 'Open menu' }).tap();
        await page.getByRole('link', { name: 'Albums' }).tap();
        await expect(page.getByRole('heading', { level: 1, name: 'Albums' })).toBeVisible();
        await expect(page.getByRole('link', { name: 'Artists', exact: true })).toBeHidden();
    });

    test('plays a tapped row and shows the full player', async ({ page, request, user }) => {
        const { album, tracks } = await longestAlbum(request, user);
        await page.goto(`/albums/${album.id}`);
        await page.getByRole('cell', { name: tracks[1].title }).first().tap();
        await expect(player(page).getByText(tracks[1].title, { exact: true })).toBeVisible();
        await player(page).getByRole('button', { name: 'Open player' }).tap();
        const dialog = page.getByRole('dialog', { name: 'Player' });
        await dialog.getByRole('button', { name: 'Next' }).tap();
        await expect(dialog.getByText(tracks[2].title, { exact: true })).toBeVisible();
        await dialog.getByRole('button', { name: 'Close player' }).tap();
        await expect(dialog).toHaveCount(0);
        await expect(trackRows(page).nth(2)).toHaveAttribute('aria-current', 'true');
    });

    test('never scrolls sideways', async ({ page, request, user }) => {
        const { album } = await longestAlbum(request, user);
        for (const url of ['/', '/albums', '/tracks', '/playlists', '/settings', `/albums/${album.id}`]) {
            await page.goto(url);
            await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
            const overflow = await page
                .getByRole('main')
                .evaluate((element) => element.scrollWidth - element.clientWidth);
            expect(overflow, url).toBe(0);
        }
    });
});
