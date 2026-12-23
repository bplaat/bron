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

    test('tabs through the login form in the order of the page', async ({ page }) => {
        await page.goto('/');
        await page.getByLabel('Username or email').focus();
        for (const next of [
            page.getByLabel('Password'),
            page.getByRole('link', { name: 'Forgot password?' }),
            page.getByRole('button', { name: 'Sign in' }),
        ]) {
            await page.keyboard.press('Tab');
            await expect(next).toBeFocused();
        }
    });

    test('asks for a password reset link', async ({ page }) => {
        await page.goto('/');
        await page.getByRole('link', { name: 'Forgot password?' }).click();
        await expect(page).toHaveURL('/forgot-password');
        await expect(page).toHaveTitle('PlaatAuth - Forgot password');
        await page.getByLabel('Username or email').fill('nobody');
        await page.getByRole('button', { name: 'Send reset link' }).click();
        await expect(page.getByText('a link is on its way')).toBeVisible();
        await page.getByRole('button', { name: 'Back to login' }).click();
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
    });

    test('rejects an invalid password reset link', async ({ page }) => {
        await page.goto('/reset-password#invalid');
        await page.getByLabel('New password', { exact: true }).fill('NewP@ssw0rd');
        await page.getByLabel('Confirm new password').fill('NewP@ssw0rd');
        await page.getByRole('button', { name: 'Set new password' }).click();
        await expect(page.getByText('This link is invalid or has expired.')).toBeVisible();
        await expect(page).toHaveURL('/reset-password');
        await page.getByRole('button', { name: 'Request a new link' }).click();
        await expect(page).toHaveURL('/forgot-password');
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

    test('uses the language of the browser', async ({ browser }) => {
        const context = await browser.newContext({ locale: 'nl-NL', storageState: undefined });
        const page = await context.newPage();
        await page.goto('/');
        await expect(page.getByRole('button', { name: 'Inloggen' })).toBeVisible();
        await expect(page.locator('html')).toHaveAttribute('lang', 'nl');
        await context.close();
    });
});
