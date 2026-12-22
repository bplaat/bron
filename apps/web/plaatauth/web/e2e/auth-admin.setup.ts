/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import path from 'node:path';
import { test as setup } from '@playwright/test';
import { loginAndWait } from './helpers.ts';

const authFile = path.join(import.meta.dirname, '../playwright/.auth/admin.json');

setup('authenticate as admin user', async ({ page }) => {
    await loginAndWait(page, 'admin');
    await page.context().storageState({ path: authFile });
});
