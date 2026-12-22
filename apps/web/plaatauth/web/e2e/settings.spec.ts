/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';

test.describe('Settings', () => {
    test('account page is pre-filled', async ({ page }) => {
        await page.goto('/settings');
        await expect(page).toHaveTitle('PlaatAuth - Settings');
        await expect(page.getByLabel('Username')).toHaveValue('test');
        await expect(page.getByLabel('Email')).toHaveValue('test@example.com');
    });

    test('updates the name', async ({ page }) => {
        await page.goto('/settings');
        await page.getByLabel('Name', { exact: true }).fill('Test User');
        await page.getByRole('button', { name: 'Save changes' }).click();
        await expect(page.getByText('Changes saved!')).toBeVisible();
    });

    test('sends an email verification link', async ({ page }) => {
        await page.goto('/settings');
        await expect(page.getByText('Not verified')).toBeVisible();
        await page.getByRole('button', { name: 'Send verification email' }).click();
        await expect(page.getByText('Check your inbox for the link.')).toBeVisible();
    });

    test('rejects an invalid verification link', async ({ page }) => {
        await page.goto('/verify-email#invalid');
        await expect(page.getByText('This link is invalid or has expired.')).toBeVisible();
        await expect(page).toHaveURL('/verify-email');
    });

    test('lists the current session', async ({ page }) => {
        await page.goto('/settings/sessions');
        await expect(page.getByText('Current')).toBeVisible();
    });

    test('shows the apps the user can open', async ({ page }) => {
        await page.goto('/');
        await expect(page.getByRole('link', { name: 'E2E App' })).toBeVisible();
    });

    test('hides admin pages', async ({ page }) => {
        await page.goto('/admin/users');
        await expect(page).toHaveURL('/');
        expect((await page.request.get('/api/admin/users')).status()).toBe(403);
    });
});
