/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';

test.describe('Auth', () => {
    test('shows login page when unauthenticated', async ({ page }) => {
        await page.goto('/');
        await expect(page).toHaveTitle(/Plaat2FA.*Login/);
        await expect(page.getByRole('heading', { name: 'Plaat2FA' })).toBeVisible();
        await expect(page.getByText('Your two-factor codes, self-hosted')).toBeVisible();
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

    test('hands an OIDC login started by the Android app over to the app', async ({ page }) => {
        await page.route('/api/auth/oidc/callback', (route) => route.fulfill({ json: { appCode: 'app-code' } }));
        // Keep the page instead of leaving for the app link
        await page.route('nl.plaatsoft.plaat2fa://**', (route) => route.abort());
        await page.goto('/auth/callback?code=code&state=state');
        await expect(page.getByText("You're signed in. Return to the Plaat2FA app to finish.")).toBeVisible();
        await expect(page.getByRole('button', { name: 'Open the Plaat2FA app' })).toBeVisible();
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
        await expect(page).toHaveTitle('Plaat2FA');
    });

    test('logs out and returns to login page', async ({ page }) => {
        await page.goto('/');
        await page.getByLabel('Email').fill('test@example.com');
        await page.getByLabel('Password').fill('password');
        await page.getByRole('button', { name: 'Sign in' }).click();
        await expect(page).toHaveTitle('Plaat2FA');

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
        await expect(page.getByText('Your two-factor codes, self-hosted')).toBeVisible();
    });
});
