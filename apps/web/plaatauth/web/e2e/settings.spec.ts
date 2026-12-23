/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';

test.describe('Settings', () => {
    test('language and theme follow the browser by default', async ({ page }) => {
        await page.goto('/settings');
        for (const label of ['Language', 'Theme']) {
            const select = page.getByLabel(label);
            await expect(select).toHaveValue('system');
            await expect(select.locator('option').first()).toHaveText('Browser default');
        }
    });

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

    test('changing the email needs the current password', async ({ page }) => {
        await page.goto('/settings');
        await page.getByLabel('Email', { exact: true }).fill('changed@example.com');
        await page.getByLabel('Password to change your email').fill('wrongpassword');
        await page.route('**/api/account', async (route) => {
            expect(route.request().postDataJSON().currentPassword).toBe('wrongpassword');
            await route.fulfill({ status: 400, json: { current_password: ['password_incorrect'] } });
        });
        await page.getByRole('button', { name: 'Save changes' }).click();
        await expect(page.getByText('The password is incorrect.')).toBeVisible();
    });

    test('a failed password change is not shown as changed', async ({ page }) => {
        await page.route('**/api/account/change-password', (route) => route.fulfill({ status: 429 }));
        await page.goto('/settings/security');
        await page.getByLabel('Current password').fill('password');
        await page.getByLabel('New password', { exact: true }).fill('NewP@ssword123');
        await page.getByLabel('Confirm new password').fill('NewP@ssword123');
        await page.getByRole('button', { name: 'Change password' }).click();
        await expect(page.getByText('Something went wrong. Please try again.')).toBeVisible();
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

test.describe('Settings in Dutch', () => {
    test.use({ locale: 'nl-NL' });

    test('validation errors of the server are translated', async ({ page }) => {
        await page.goto('/settings/security');
        await page.getByLabel('Huidig wachtwoord').fill('password');
        await page.getByLabel('Nieuw wachtwoord', { exact: true }).fill('weakpassword');
        await page.getByLabel('Bevestig nieuw wachtwoord').fill('weakpassword');
        await page.getByRole('button', { name: 'Wachtwoord wijzigen' }).click();
        await expect(page.getByText('Gebruik minstens een hoofdletter')).toBeVisible();
    });
});
