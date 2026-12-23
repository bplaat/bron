/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';

test.describe('Admin', () => {
    test('opens the admin pages from the user menu', async ({ page }) => {
        await page.goto('/');
        await page.getByRole('button', { name: 'Test admin' }).click();
        await page.getByRole('button', { name: 'Admin', exact: true }).click();
        await expect(page).toHaveTitle('PlaatAuth - Users');
        await expect(page.getByRole('link', { name: 'Manage apps' })).toBeVisible();
    });

    test('lists the users', async ({ page }) => {
        await page.goto('/admin/users');
        await expect(page).toHaveTitle('PlaatAuth - Users');
        await expect(page.getByRole('cell', { name: 'test@example.com' })).toBeVisible();
    });

    test('creates a group with a member', async ({ page }) => {
        await page.goto('/admin/groups');
        await page.getByRole('button', { name: 'Create group' }).click();
        await page.getByLabel('Name', { exact: true }).fill('e2e-group');
        await page.getByText(/\(test\)$/).click();
        await page.getByRole('button', { name: 'Save' }).click();
        await expect(page.getByRole('cell', { name: 'e2e-group' })).toBeVisible();
    });

    test('creates an OIDC app and shows its secret once', async ({ page }) => {
        await page.goto('/admin/apps');
        await page.getByRole('button', { name: 'Create app' }).click();
        await page.getByLabel('Name', { exact: true }).fill('E2E Created');
        await page.getByLabel('Slug').fill('e2e-created');
        const redirectUris = page.getByLabel('Redirect URIs');
        await redirectUris.click();
        await page.keyboard.type('https://created.example.com/callback\nhttps://created.example.com/other');
        await expect(redirectUris).toHaveValue(
            'https://created.example.com/callback\nhttps://created.example.com/other',
        );
        await page.getByRole('button', { name: 'Save' }).click();

        await expect(page.getByRole('heading', { name: 'App credentials' })).toBeVisible();
        await expect(page.getByLabel('Client secret')).not.toHaveValue('');
        await expect(page.getByLabel('Issuer')).toHaveValue(new URL(page.url()).origin);
        await page.getByRole('button', { name: 'Done' }).click();
        // Apps without an uploaded icon show their first letter
        const cell = page.getByRole('cell', { name: /E2E Created/ });
        await expect(cell).toBeVisible();
        await expect(cell.locator('.app-icon')).toHaveText('E');
    });

    test('shows the events', async ({ page }) => {
        await page.goto('/admin/events');
        await expect(page).toHaveTitle('PlaatAuth - Events');
        await expect(page.getByText('Login').first()).toBeVisible();
    });
});
