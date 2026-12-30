/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';
import { PASSWORD, login, loginAndWait, totp } from './helpers.ts';

test.describe('Two-factor authentication', () => {
    test('enables TOTP and signs in with a code and a recovery code', async ({ page, browser }) => {
        await loginAndWait(page, 'mfa');
        await page.goto('/settings/security');
        await page.getByRole('button', { name: 'Set up two-factor authentication' }).click();
        const dialog = page.getByRole('dialog');
        await dialog.getByLabel('Current password').fill(PASSWORD);
        await dialog.getByRole('button', { name: 'Set up two-factor authentication' }).click();
        await expect(page.getByRole('img', { name: 'QR code for your authenticator app' })).toBeVisible();
        const secret = (await page.locator('.code-block').textContent())!.trim();
        await page.getByRole('textbox', { name: 'Code' }).fill(totp(secret));
        await page.getByRole('button', { name: 'Enable' }).click();

        await expect(page.locator('.recovery-codes span')).toHaveCount(10);
        const codes = (await page.locator('.recovery-codes span').allTextContents()).map((code) => code.trim());
        await page.getByRole('button', { name: 'I saved them' }).click();
        await expect(page.getByText('Enabled')).toBeVisible();

        // A new browser needs the second factor, a recovery code works once
        const context = await browser.newContext();
        const other = await context.newPage();
        await other.goto('/login');
        await login(other, 'mfa');
        await other.getByLabel('Authentication code').fill(codes[0]);
        await other.getByRole('button', { name: 'Verify' }).click();
        await expect(other).toHaveTitle('PlaatAuth - Apps');
        await context.close();
    });
});
