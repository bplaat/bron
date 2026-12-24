/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';
import { login } from './helpers.ts';

test.describe('Login', () => {
    test('asks to log in and returns to the page after it', async ({ page }) => {
        await page.goto('/albums');
        await expect(page.getByRole('heading', { name: 'Log in to BassieMusic' })).toBeVisible();
        await page.getByLabel('Email').fill('test@example.com');
        await page.getByLabel('Password').fill('password');
        await page.getByRole('button', { name: 'Log in', exact: true }).click();
        await expect(page.getByRole('heading', { level: 1, name: 'Albums' })).toBeVisible();
    });

    test('shows an error for a wrong password', async ({ page }) => {
        await login(page, 'test@example.com', 'wrong');
        await expect(page.getByText('Wrong email or password.')).toBeVisible();
    });

    test('logs out', async ({ page }) => {
        await login(page, 'test@example.com', 'password');
        await page.getByRole('button', { name: 'Log out' }).click();
        await expect(page.getByRole('heading', { name: 'Log in to BassieMusic' })).toBeVisible();
        expect(await page.evaluate(() => localStorage.getItem('token'))).toBeNull();
    });

    test('shows the login in Dutch', async ({ browser, baseURL }) => {
        const page = await browser.newPage({ locale: 'nl-NL', baseURL });
        await page.goto('/');
        await expect(page.getByRole('heading', { name: 'Log in bij BassieMusic' })).toBeVisible();
        await page.close();
    });
});
