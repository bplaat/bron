/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';
import { ADMIN_STATE, PASSWORD } from './helpers.ts';

test.use({ storageState: ADMIN_STATE });

test.describe('Admin', () => {
    test('creates, edits and deletes a user', async ({ page }) => {
        const email = `e2e-${crypto.randomUUID()}@example.com`;
        const row = page.getByRole('row').filter({ hasText: email });
        await page.goto('/admin/users');
        await page.getByRole('button', { name: 'Create user' }).click();
        await page.getByLabel('First name').fill('New');
        await page.getByLabel('Last name').fill('Listener');
        await page.getByLabel('Email').fill(email);
        await page.getByLabel('Password').fill(PASSWORD);
        await page.getByRole('button', { name: 'Create', exact: true }).click();
        await expect(row).toContainText('New Listener');

        await row.getByRole('button', { name: 'Edit user' }).click();
        await page.getByLabel('First name').fill('Old');
        await page.getByRole('button', { name: 'Save', exact: true }).click();
        await expect(row).toContainText('Old Listener');

        await row.getByRole('button', { name: 'Delete user' }).click();
        await page.getByRole('button', { name: 'Delete', exact: true }).click();
        await expect(row).toHaveCount(0);
    });

    test('scans the library', async ({ page }) => {
        await page.goto('/admin/library');
        await expect(page.getByRole('heading', { level: 1, name: 'Library' })).toBeVisible();
        const scan = page.waitForResponse(/\/api\/library\/scan$/);
        await page.getByRole('button', { name: 'Full scan' }).click();
        expect((await scan).ok()).toBe(true);
        await expect(page.getByRole('button', { name: 'Full scan' })).toBeEnabled();
        await expect(page.getByText(/^Last scan:/)).toBeVisible();
        await expect(
            page.getByText('3 tracks are only known from Deezer or Spotify, and have no file yet.'),
        ).toBeVisible();
    });

    test('shows the sessions of all users', async ({ page }) => {
        await page.goto('/admin/sessions');
        await expect(page.getByRole('article').first()).toContainText('@example.com');
    });
});
