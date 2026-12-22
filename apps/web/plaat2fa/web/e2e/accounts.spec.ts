/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';
import { createAccount, deleteAccounts, TEST_SECRET, totp } from './helpers.ts';

// A fixed time in the middle of a period, so codes don't change during a test
const FIXED_TIME = new Date('2026-01-01T12:00:10Z');

test.describe('Accounts', () => {
    test.use({ permissions: ['clipboard-read', 'clipboard-write'] });

    test('home page loads with correct title', async ({ page }) => {
        await page.goto('/');
        await expect(page).toHaveTitle('Plaat2FA');
        await expect(page.getByRole('button', { name: 'Add account' })).toBeVisible();
    });

    test('shows the correct live TOTP code', async ({ page }) => {
        await page.clock.setFixedTime(FIXED_TIME);
        await createAccount(page, 'E2E Live');
        await page.goto('/');

        const code = totp(TEST_SECRET, FIXED_TIME.getTime() / 1000);
        const card = page.locator('.account-card').filter({ hasText: 'E2E Live' });
        await expect(card.locator('.account-card-code')).toHaveText(`${code.slice(0, 3)} ${code.slice(3)}`);
        await expect(card.locator('.progress-ring')).toBeVisible();

        await deleteAccounts(page, 'E2E Live');
    });

    test('copies a code by clicking the account', async ({ page }) => {
        await page.clock.setFixedTime(FIXED_TIME);
        await createAccount(page, 'E2E Copy');
        await page.goto('/');

        await page.getByTitle('Copy code of E2E Copy').click();
        await expect(page.getByText('Code copied!')).toBeVisible();
        expect(await page.evaluate('navigator.clipboard.readText()')).toBe(
            totp(TEST_SECRET, FIXED_TIME.getTime() / 1000),
        );

        await deleteAccounts(page, 'E2E Copy');
    });

    test('hides and shows the codes', async ({ page }) => {
        await createAccount(page, 'E2E Hide');
        await page.goto('/');

        const code = page.locator('.account-card').filter({ hasText: 'E2E Hide' }).locator('.account-card-code');
        await page.getByRole('button', { name: 'Hide codes' }).click();
        await expect(code).toHaveText('••• •••');
        await page.getByRole('button', { name: 'Show codes' }).click();
        await expect(code).toHaveText(/^\d{3} \d{3}$/);

        await deleteAccounts(page, 'E2E Hide');
    });

    test('creates an account from an otpauth link', async ({ page }) => {
        await page.goto('/accounts/create');
        await expect(page).toHaveTitle(/Plaat2FA.*Add account/);

        await page
            .getByLabel('otpauth link')
            .fill(`otpauth://totp/E2E%20Link:link@example.com?secret=${TEST_SECRET}&digits=8`);
        await page.getByRole('button', { name: 'Fill in' }).click();
        await expect(page.getByLabel('Service')).toHaveValue('E2E Link');
        await expect(page.getByLabel('Account', { exact: true })).toHaveValue('link@example.com');
        await expect(page.getByLabel('Digits')).toHaveValue('8');

        await page.getByRole('button', { name: 'Add account' }).last().click();
        await expect(page.getByText('Account added!')).toBeVisible();
        await expect(
            page.locator('.account-card').filter({ hasText: 'E2E Link' }).locator('.account-card-code'),
        ).toHaveText(/^\d{4} \d{4}$/);

        await deleteAccounts(page, 'E2E Link');
    });

    test('shows an error for an invalid otpauth link', async ({ page }) => {
        await page.goto('/accounts/create');
        await page.getByLabel('otpauth link').fill('https://example.com');
        await page.getByRole('button', { name: 'Fill in' }).click();
        await expect(page.getByText('This is not a valid otpauth link.')).toBeVisible();
    });

    test('creates an account manually with a preview', async ({ page }) => {
        await page.goto('/accounts/create');
        await page.getByLabel('Service').fill('E2E Manual');
        await page.getByLabel('Secret key').fill(TEST_SECRET);
        await expect(page.locator('.account-form-preview .account-card-code')).toHaveText(/^\d{3} \d{3}$/);

        await page.getByRole('button', { name: 'Add account' }).last().click();
        await expect(page.getByText('Account added!')).toBeVisible();
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Manual' })).toBeVisible();

        await deleteAccounts(page, 'E2E Manual');
    });

    test('shows a validation error for an invalid secret', async ({ page }) => {
        await page.goto('/accounts/create');
        await page.getByLabel('Service').fill('E2E Invalid');
        await page.getByLabel('Secret key').fill('not base32!');
        await page.getByRole('button', { name: 'Add account' }).last().click();
        await expect(page.getByText('Errors occurred.')).toBeVisible();
    });

    test('edits and deletes an account', async ({ page }) => {
        await createAccount(page, 'E2E Edit');
        await page.goto('/');

        await page.getByTitle('Edit E2E Edit').click();
        await expect(page).toHaveTitle(/Plaat2FA.*Edit account/);
        await expect(page.getByLabel('Service')).toHaveValue('E2E Edit');
        await page.getByLabel('Service').fill('E2E Edited');
        await page.getByRole('button', { name: 'Save' }).click();
        await expect(page.getByText('Account saved!')).toBeVisible();

        await page.getByTitle('Edit E2E Edited').click();
        await page.getByRole('button', { name: 'Delete account' }).click();
        await page.getByRole('dialog').getByRole('button', { name: 'Delete account' }).click();
        await expect(page.getByText('Account deleted.')).toBeVisible();
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Edited' })).toHaveCount(0);
    });

    test('generates HOTP codes on request', async ({ page }) => {
        await createAccount(page, 'E2E Counter', { otpType: 'hotp', counter: 0 });
        await page.goto('/');

        const card = page.locator('.account-card').filter({ hasText: 'E2E Counter' });
        await expect(card.locator('.account-card-code')).toHaveText('••• •••');
        await card.getByTitle('Generate code').click();
        await expect(card.locator('.account-card-code')).toHaveText(/^\d{3} \d{3}$/);

        await deleteAccounts(page, 'E2E Counter');
    });

    test('filters accounts with the search field', async ({ page }) => {
        await createAccount(page, 'E2E Search Alpha');
        await createAccount(page, 'E2E Search Beta');
        await page.goto('/');

        await page.getByPlaceholder('Search accounts…').fill('search alpha');
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Search Alpha' })).toBeVisible();
        await expect(page.locator('.account-card').filter({ hasText: 'E2E Search Beta' })).toHaveCount(0);

        await page.getByPlaceholder('Search accounts…').fill('no such account at all');
        await expect(page.getByText('No accounts match your search.')).toBeVisible();

        await deleteAccounts(page, 'E2E Search');
    });
});
