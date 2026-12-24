/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test as setup } from '@playwright/test';
import { ADMIN_STATE, login } from './helpers.ts';

setup('log in as admin', async ({ page }) => {
    await login(page, 'testadmin@example.com', 'password');
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Home');
    await page.context().storageState({ path: ADMIN_STATE });
});
