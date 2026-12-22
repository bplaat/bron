/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';
import { login, loginAndWait } from './helpers.ts';

test.describe('Auth', () => {
    test('shows login page when unauthenticated', async ({ page }) => {
        await page.goto('/');
        await expect(page).toHaveTitle('PlaatAuth - Login');
        await expect(page.getByRole('heading', { name: 'PlaatAuth' })).toBeVisible();
        await expect(page.getByLabel('Username or email')).toBeVisible();
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
    });

    test('shows error on invalid credentials', async ({ page }) => {
        await page.goto('/');
        await login(page, 'nobody', 'Wrong123!');
        await expect(page.getByText('Invalid username, email or password.')).toBeVisible();
    });

    test('logs in with email and returns to the requested page', async ({ page }) => {
        await page.goto('/settings/sessions');
        await login(page, 'test@example.com');
        await expect(page).toHaveTitle('PlaatAuth - Sessions');
        await expect(page).toHaveURL('/settings/sessions');
    });

    test('never continues to another origin after login', async ({ page }) => {
        await page.goto('/login?next=//evil.example.com/');
        await login(page, 'test');
        await expect(page).toHaveTitle('PlaatAuth - Apps');
        await expect(page).toHaveURL('/');
    });

    test('logs out from the user menu', async ({ page }) => {
        await loginAndWait(page, 'test');
        await page
            .locator('header button')
            .filter({ has: page.locator('.avatar') })
            .click();
        await page.getByRole('button', { name: 'Sign out' }).click();
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
        await page.goto('/settings');
        await expect(page).toHaveTitle('PlaatAuth - Login');
    });

    test('changing API requests need the CSRF header', async ({ page }) => {
        await loginAndWait(page, 'test');
        const res = await page.request.put('/api/account', {
            data: { name: 'Evil', email: 'test@example.com', theme: 'system', language: 'en' },
        });
        expect(res.status()).toBe(403);
    });
});
