/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Buffer } from 'node:buffer';
import { expect, test } from '@playwright/test';
import { deleteAccounts } from './helpers.ts';

const TWOFAUTH_EXPORT = JSON.stringify({
    app: '2fauth_v5.4.3',
    schema: 1,
    datetime: '2026-01-01T00:00:00.000000Z',
    data: [
        {
            otp_type: 'totp',
            service: 'E2E Import One',
            account: 'one@example.com',
            secret: 'GEZDGNBVGY3TQOJQ',
            digits: 6,
            algorithm: 'sha1',
            period: 30,
        },
        {
            otp_type: 'hotp',
            service: 'E2E Import Two',
            account: 'two@example.com',
            secret: 'MFRGGZDFMZTWQ2LK',
            digits: 6,
            algorithm: 'sha1',
            counter: 3,
        },
    ],
});

test.describe('Settings', () => {
    test('language and theme follow the browser by default', async ({ page }) => {
        await page.goto('/settings');
        for (const label of ['Language', 'Theme']) {
            const select = page.getByLabel(label);
            await expect(select).toHaveValue('system');
            await expect(select.locator('option').first()).toHaveText('Browser default');
        }
    });

    test('account settings page loads with correct title', async ({ page }) => {
        await page.goto('/settings');
        await expect(page).toHaveTitle(/Plaat2FA.*Settings/);
        await expect(page.getByRole('heading', { name: 'Account' })).toBeVisible();
    });

    test('changing the email needs the current password', async ({ page }) => {
        await page.goto('/settings');
        await expect(page.getByLabel('Password to change your email')).toHaveCount(0);
        await page.getByLabel('Email', { exact: true }).fill('changed@example.com');
        await page.getByLabel('Password to change your email').fill('wrongpassword');
        await page.getByRole('button', { name: 'Save changes' }).click();
        await expect(page.getByText('The password is incorrect.')).toBeVisible();
    });

    test('profile form is pre-filled with user data', async ({ page }) => {
        await page.goto('/settings');
        await expect(page.getByLabel('First name')).toHaveValue('Test');
        await expect(page.getByLabel('Last name')).toHaveValue('User');
        await expect(page.getByLabel('Email')).toHaveValue('test@example.com');
    });

    test('profile form shows both profile and password sections', async ({ page }) => {
        await page.goto('/settings');
        await expect(page.getByRole('heading', { name: 'Profile' })).toBeVisible();
        await expect(page.getByRole('heading', { name: 'Change password' })).toBeVisible();
    });

    test('save changes button is present', async ({ page }) => {
        await page.goto('/settings');
        await expect(page.getByRole('button', { name: 'Save changes' })).toBeVisible();
    });

    test('change password button is present', async ({ page }) => {
        await page.goto('/settings');
        await expect(page.getByRole('button', { name: 'Change password' })).toBeVisible();
    });

    test('sessions page loads with correct title', async ({ page }) => {
        await page.goto('/settings/sessions');
        await expect(page).toHaveTitle(/Plaat2FA.*Sessions/);
        await expect(page.getByRole('heading', { name: 'Active sessions' })).toBeVisible();
    });

    test('sessions page shows current session badge', async ({ page }) => {
        await page.goto('/settings/sessions');
        await expect(page.getByText('Current')).toBeVisible();
    });

    test('settings navigation sidebar has account, sessions, imports links', async ({ page }) => {
        await page.goto('/settings');
        await expect(page.getByRole('link', { name: 'Account' })).toBeVisible();
        await expect(page.getByRole('link', { name: 'Sessions' })).toBeVisible();
        await expect(page.getByRole('link', { name: 'Imports' })).toBeVisible();
        await expect(page.getByRole('link', { name: 'Exports' })).toBeVisible();
    });

    test('imports page loads correctly', async ({ page }) => {
        await page.goto('/settings/imports');
        await expect(page).toHaveTitle(/Plaat2FA.*Imports/);
        await expect(page.getByRole('heading', { name: 'Import accounts' })).toBeVisible();
    });

    test('account page has theme and language selects', async ({ page }) => {
        await page.goto('/settings');
        await expect(page.getByLabel('Theme')).toBeVisible();
        await expect(page.getByLabel('Language')).toBeVisible();
    });

    test('save profile changes shows success message', async ({ page }) => {
        await page.goto('/settings');
        await page.getByRole('button', { name: 'Save changes' }).click();
        await expect(page.getByText('Changes saved!')).toBeVisible();
    });

    test('change password with wrong current password shows error', async ({ page }) => {
        await page.goto('/settings');
        await page.getByLabel('Current password').fill('wrongpassword');
        await page.getByLabel('New password', { exact: true }).fill('NewP@ssword123');
        await page.getByLabel('Confirm new password').fill('NewP@ssword123');
        await page.getByRole('button', { name: 'Change password' }).click();
        await expect(page.getByText('The password is incorrect.')).toBeVisible();
    });

    test('change password with a different confirm password shows error', async ({ page }) => {
        await page.goto('/settings');
        await page.getByLabel('Current password').fill('password');
        await page.getByLabel('New password', { exact: true }).fill('NewP@ssword123');
        await page.getByLabel('Confirm new password').fill('NewP@ssword124');
        await page.getByRole('button', { name: 'Change password' }).click();
        await expect(page.getByText('The passwords are not the same.')).toBeVisible();
    });

    test('an ended session returns to the login page', async ({ page }) => {
        await page.goto('/settings');
        await page.route('**/api/users/*/sessions?*', (route) => route.fulfill({ status: 401 }));
        await page.getByRole('link', { name: 'Sessions' }).click();
        await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible();
    });

    test('revoke a non-current session with confirm dialog', async ({ page }) => {
        // Create a second session via API login
        await page.request.post('/api/auth/login', {
            data: JSON.stringify({ email: 'test@example.com', password: 'password' }),
            headers: { 'Content-Type': 'application/json' },
        });

        await page.goto('/settings/sessions');

        // There should now be at least one non-current session with a Revoke button
        const revokeBtn = page.getByRole('button', { name: 'Revoke' }).first();
        await expect(revokeBtn).toBeVisible();
        await revokeBtn.click();

        await expect(page.getByText('Revoke this session? That device will be signed out.')).toBeVisible();
        await page.getByRole('button', { name: 'Revoke' }).last().click();

        await expect(page.getByText('Revoke this session? That device will be signed out.')).not.toBeVisible();
    });

    test('imports accounts from a 2FAuth backup file', async ({ page }) => {
        await page.goto('/settings/imports');
        await page.getByLabel('Backup file').setInputFiles({
            name: '2fauth.json',
            mimeType: 'application/json',
            buffer: Buffer.from(TWOFAUTH_EXPORT),
        });
        await page.getByRole('button', { name: 'Read backup' }).click();
        await expect(page.getByText('Found 2 accounts in a 2FAuth backup.')).toBeVisible();
        await page.getByRole('button', { name: 'Import 2 accounts' }).click();

        await expect(page.getByText('Imported 2 accounts!')).toBeVisible();
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Import One' })).toBeVisible();
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Import Two' })).toBeVisible();

        // Importing again marks the accounts as duplicates and selects none of them
        await page.goto('/settings/imports');
        await page.getByLabel('Backup or otpauth links').fill(TWOFAUTH_EXPORT);
        await page.getByRole('button', { name: 'Read backup' }).click();
        await expect(page.getByText('Already added')).toHaveCount(2);
        await expect(page.getByRole('button', { name: 'Import 0 accounts' })).toBeDisabled();

        await deleteAccounts(page, 'E2E Import');
    });

    test('shows an error for an unreadable backup', async ({ page }) => {
        await page.goto('/settings/imports');
        await page.getByLabel('Backup or otpauth links').fill('this is not a backup');
        await page.getByRole('button', { name: 'Read backup' }).click();
        await expect(page.getByText(/Can't read this backup/)).toBeVisible();
    });

    test('downloads exports', async ({ page }) => {
        await page.goto('/settings/exports');
        await expect(page).toHaveTitle(/Plaat2FA.*Exports/);

        const downloadPromise = page.waitForEvent('download');
        await page.getByRole('button', { name: 'Download' }).first().click();
        expect((await downloadPromise).suggestedFilename()).toBe('plaat2fa-export.json');

        const otpauthPromise = page.waitForEvent('download');
        await page.getByRole('button', { name: 'Download' }).last().click();
        expect((await otpauthPromise).suggestedFilename()).toBe('plaat2fa-export.txt');
    });
});

test.describe('Settings in Dutch', () => {
    test.use({ locale: 'nl-NL' });

    test('validation errors of the server are translated', async ({ page }) => {
        await page.goto('/settings');
        await page.getByLabel('Huidig wachtwoord').fill('password');
        await page.getByLabel('Nieuw wachtwoord', { exact: true }).fill('weakpassword');
        await page.getByLabel('Nieuw wachtwoord bevestigen').fill('weakpassword');
        await page.getByRole('button', { name: 'Wachtwoord wijzigen' }).click();
        await expect(page.getByText('Gebruik minstens een hoofdletter')).toBeVisible();
    });
});
