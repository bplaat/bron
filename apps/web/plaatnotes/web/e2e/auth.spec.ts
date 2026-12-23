/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';

test.describe('Auth', () => {
    test('shows login page when unauthenticated', async ({ page }) => {
        await page.goto('/');
        await expect(page).toHaveTitle(/PlaatNotes.*Login/);
        await expect(page.getByRole('heading', { name: 'PlaatNotes' })).toBeVisible();
        await expect(page.getByText('Sign in to your account')).toBeVisible();
        await expect(page.getByLabel('Email')).toBeVisible();
        await expect(page.getByLabel('Password')).toBeVisible();
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
        await expect(page.getByRole('button', { name: /Sign in with/ })).toHaveCount(0);
    });

    test('shows error on OIDC callback without code and returns to login', async ({ page }) => {
        await page.goto('/auth/callback?state=unknown');
        await expect(page.getByText('Signing in failed. Please try again.')).toBeVisible();
        await page.getByRole('button', { name: 'Back to sign in' }).click();
        await expect(page).toHaveURL('/');
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
    });

    test('shows error on invalid credentials', async ({ page }) => {
        await page.goto('/');
        await page.getByLabel('Email').fill('wrong@example.com');
        await page.getByLabel('Password').fill('wrongpassword');

        const loginResponse = page.waitForResponse(
            (response) => response.url().endsWith('/api/auth/login') && response.request().method() === 'POST',
        );
        await page.getByRole('button', { name: 'Sign in' }).click();
        expect((await loginResponse).status()).toBe(401);
        await expect(page.getByText('Invalid email or password.')).toBeVisible();
        await expect(page).toHaveURL('/');
    });

    test('redirects to home on successful login', async ({ page }) => {
        await page.goto('/');
        await page.getByLabel('Email').fill('test@example.com');
        await page.getByLabel('Password').fill('password');
        await page.getByRole('button', { name: 'Sign in' }).click();
        await expect(page).toHaveTitle('PlaatNotes');
    });

    test('tabs through the login form in the order of the page', async ({ page }) => {
        await page.goto('/');
        await page.getByLabel('Email').focus();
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
        await expect(page).toHaveURL('/auth/forgot-password');
        await expect(page).toHaveTitle('PlaatNotes - Forgot password');
        await page.getByLabel('Email').fill('nobody@example.com');
        await page.getByRole('button', { name: 'Send reset link' }).click();
        await expect(page.getByText('a link is on its way')).toBeVisible();
        await page.getByRole('button', { name: 'Back to login' }).click();
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
    });

    test('rejects an invalid password reset link', async ({ page }) => {
        await page.goto('/auth/reset-password#invalid');
        await page.getByLabel('New password', { exact: true }).fill('NewP@ssw0rd');
        await page.getByLabel('Confirm new password').fill('NewP@ssw0rd');
        await page.getByRole('button', { name: 'Set new password' }).click();
        await expect(page.getByText('This link is invalid or has expired.')).toBeVisible();
        await expect(page).toHaveURL('/auth/reset-password');
        await page.getByRole('button', { name: 'Request a new link' }).click();
        await expect(page).toHaveURL('/auth/forgot-password');
    });

    test('logs out and returns to login page', async ({ page }) => {
        await page.goto('/');
        await page.getByLabel('Email').fill('test@example.com');
        await page.getByLabel('Password').fill('password');
        await page.getByRole('button', { name: 'Sign in' }).click();
        await expect(page).toHaveTitle('PlaatNotes');

        // Open user dropdown and click Sign out
        await page
            .locator('header button')
            .filter({ has: page.locator('.avatar') })
            .click();
        await page.getByRole('button', { name: 'Sign out' }).click();

        // Should return to login page
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
    });

    test('unauthenticated access to protected route shows login page', async ({ page }) => {
        await page.goto('/archive');
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
        await expect(page.getByText('Sign in to your account')).toBeVisible();
    });

    test('uses the language of the browser', async ({ browser }) => {
        const context = await browser.newContext({ locale: 'nl-NL', storageState: undefined });
        const page = await context.newPage();
        await page.goto('/');
        await expect(page.getByRole('button', { name: 'Aanmelden' })).toBeVisible();
        await expect(page.locator('html')).toHaveAttribute('lang', 'nl');
        await context.close();
    });
});
