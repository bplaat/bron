/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';
import { authState, createAccount, deleteAccounts } from './helpers.ts';

test.describe('Groups', () => {
    test('groups page loads with correct title', async ({ page }) => {
        await page.goto('/groups');
        await expect(page).toHaveTitle(/Plaat2FA.*Groups/);
        await expect(page.getByRole('heading', { name: 'Groups' })).toBeVisible();
    });

    test('creates, renames and deletes a group', async ({ page }) => {
        await page.goto('/groups');
        await page.getByLabel('Group name').fill('E2E Group');
        await page.getByRole('button', { name: 'Add group' }).click();
        await expect(page.getByText('E2E Group')).toBeVisible();

        await page.getByTitle('Rename E2E Group').click();
        await page.getByLabel('Group name').last().fill('E2E Renamed');
        await page.getByTitle('Save').click();
        await expect(page.getByText('E2E Renamed')).toBeVisible();

        await page.getByTitle('Delete E2E Renamed').click();
        await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click();
        await expect(page.getByText('E2E Renamed')).toHaveCount(0);
    });

    test('filters the accounts by group', async ({ page }) => {
        const { userId, headers } = await authState(page);
        const res = await page.request.post(`/api/users/${userId}/groups`, {
            headers,
            data: JSON.stringify({ name: 'E2E Filter' }),
        });
        const group = await res.json();
        await createAccount(page, 'E2E Grouped', { groupId: group.id });
        await createAccount(page, 'E2E Ungrouped');

        await page.goto('/');
        await page.getByRole('button', { name: 'E2E Filter' }).click();
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Grouped' })).toBeVisible();
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Ungrouped' })).toHaveCount(0);
        await page.getByRole('button', { name: 'All', exact: true }).click();
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Ungrouped' })).toBeVisible();

        await deleteAccounts(page, 'E2E Grouped');
        await deleteAccounts(page, 'E2E Ungrouped');
        await page.request.delete(`/api/groups/${group.id}`, { headers });
    });
});
