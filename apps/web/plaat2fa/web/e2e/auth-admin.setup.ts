/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import path from 'node:path';
import { test as setup } from '@playwright/test';

const authFile = path.join(import.meta.dirname, '../playwright/.auth/admin.json');

setup('authenticate as admin user', async ({ page }) => {
    await page.goto('/');
    await page.getByLabel(/email/i).fill('testadmin@example.com');
    await page.getByLabel(/password/i).fill('password');
    // The session is a cookie, it is there once the app loaded the user
    const validated = page.waitForResponse((res) => res.url().endsWith('/api/auth/validate') && res.ok());
    await page.getByRole('button', { name: 'Sign in' }).click();
    await validated;
    await page.context().storageState({ path: authFile });
});
