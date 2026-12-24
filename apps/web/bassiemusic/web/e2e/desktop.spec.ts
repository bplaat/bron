/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect } from '@playwright/test';
import { type DesktopResponse } from '../src-gen/api.ts';
import { test } from './helpers.ts';

test('the desktop app has no login and keeps its appearance', async ({ browser, baseURL, user }) => {
    const context = await browser.newContext({
        baseURL,
        storageState: { cookies: [], origins: [] },
        // The desktop app answers without a session, here the server still needs one
        extraHTTPHeaders: { Authorization: `Bearer ${user.token}` },
    });
    await context.addInitScript('window.ipc = { postMessage() {} };');
    await context.route('**/api/desktop', (route) =>
        route.fulfill({
            json: {
                folder: '/home/user/Music',
                syncing: false,
                downloadedFiles: 0,
                totalDownloads: 0,
                downloadedBytes: 0,
                totalBytes: 0,
                libraryPinned: false,
            } satisfies DesktopResponse,
        }),
    );
    const page = await context.newPage();
    await page.goto('/settings');
    await expect(page.getByText('/home/user/Music')).toBeVisible();
    await page.getByLabel('Theme').selectOption('Dark');
    await page.reload();
    await expect(page.getByLabel('Theme')).toHaveValue('dark');
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    await expect(page.getByRole('button', { name: 'Log out' })).toHaveCount(0);

    // The buttons know if there is a page to go to
    const back = page.getByRole('button', { name: 'Back' });
    const forward = page.getByRole('button', { name: 'Forward' });
    await expect(back).toBeDisabled();
    await expect(forward).toBeDisabled();
    await page.getByRole('link', { name: 'Albums' }).click();
    await expect(page).toHaveURL('/albums');
    await expect(forward).toBeDisabled();
    await back.click();
    await expect(page).toHaveURL('/settings');
    await expect(back).toBeDisabled();
    await forward.click();
    await expect(page).toHaveURL('/albums');
    await expect(forward).toBeDisabled();
    await context.close();
});
