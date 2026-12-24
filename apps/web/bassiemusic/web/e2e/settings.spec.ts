/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect } from '@playwright/test';
import { PASSWORD, test } from './helpers.ts';

test.describe('Settings', () => {
    test('saves the profile', async ({ page }) => {
        await page.goto('/settings');
        await page.getByLabel('First name').fill('Changed');
        await page.getByRole('button', { name: 'Save changes' }).click();
        await expect(page.getByText('Changes saved!')).toBeVisible();
        await page.reload();
        await expect(page.getByLabel('First name')).toHaveValue('Changed');
    });

    test('changes the theme and language', async ({ page }) => {
        await page.goto('/settings');
        await page.getByLabel('Theme').selectOption('dark');
        await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
        await page.getByLabel('Language').selectOption('nl');
        await expect(page.getByRole('heading', { level: 1, name: 'Instellingen' })).toBeVisible();
        await page.reload();
        await expect(page.getByRole('heading', { level: 1, name: 'Instellingen' })).toBeVisible();
        await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    });

    test('changes the password', async ({ page }) => {
        await page.goto('/settings');
        await page.getByLabel('Current password').fill('Wrong1234!');
        await page.getByLabel('New password', { exact: true }).fill('Changed1234!');
        await page.getByLabel('Confirm new password').fill('different');
        await page.getByRole('button', { name: 'Change password' }).click();
        await expect(page.getByText('The passwords are not the same.')).toBeVisible();
        await page.getByLabel('Confirm new password').fill('Changed1234!');
        await page.getByRole('button', { name: 'Change password' }).click();
        await expect(page.getByText('The password is incorrect.')).toBeVisible();
        await page.getByLabel('Current password').fill(PASSWORD);
        await page.getByRole('button', { name: 'Change password' }).click();
        await expect(page.getByText('Password changed!')).toBeVisible();
    });

    test('shows the current session', async ({ page }) => {
        await page.goto('/settings/sessions');
        await expect(page.getByRole('article').filter({ hasText: 'Current' })).toHaveCount(1);
    });

    test('hides the admin pages', async ({ page }) => {
        await page.goto('/admin/users');
        await expect(page.getByText("This page doesn't exist")).toBeVisible();
        await expect(page.getByRole('link', { name: 'Users' })).toHaveCount(0);
    });
});
