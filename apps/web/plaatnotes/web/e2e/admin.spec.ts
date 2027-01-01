/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test, type Page } from '@playwright/test';

async function authState(page: Page): Promise<{ userId: string; headers: Record<string, string> }> {
    if (!page.url().startsWith('http')) await page.goto('/');
    // The requests of the page share its session cookie, changing ones need the CSRF header
    const headers = { 'X-Requested-With': 'e2e', 'Content-Type': 'application/json' };
    const res = await page.request.get('/api/auth/validate', { headers });
    const { user } = await res.json();
    return { userId: user.id, headers };
}

test.describe('Admin - Users', () => {
    test('admin users page loads with correct title', async ({ page }) => {
        await page.goto('/admin/users');
        await expect(page).toHaveTitle(/PlaatNotes.*Users/);
        await expect(page.getByRole('heading', { name: 'Users' })).toBeVisible();
    });

    test('users table shows existing users', async ({ page }) => {
        await page.goto('/admin/users');
        // At minimum the two seeded test users should be visible
        await expect(page.getByRole('cell', { name: /Test/ }).first()).toBeVisible();
    });

    test('create user via dialog', async ({ page }) => {
        await page.goto('/admin/users');

        await page.getByRole('button', { name: 'Create user' }).click();

        const dialog = page.getByRole('dialog');
        await expect(dialog).toBeVisible();
        await expect(dialog.getByRole('heading', { name: 'Create user' })).toBeVisible();

        await dialog.getByLabel('First name').fill('New');
        await dialog.getByLabel('Last name').fill('van der Person');
        await dialog.getByLabel('Email').fill(`newperson-${Date.now()}@example.com`);
        await dialog.getByLabel('Password').fill('Password123!');

        const email = await dialog.getByLabel('Email').inputValue();

        await dialog.getByRole('button', { name: 'Create' }).click();

        // Dialog should close and user should appear in the table
        await expect(dialog).not.toBeVisible();
        const row = page.getByRole('row', { name: /New van der Person/ });
        await expect(row).toBeVisible();
        // Dutch name particles are skipped in the avatar
        await expect(row.getByText('NP', { exact: true })).toBeVisible();

        // Cleanup: find and delete the created user
        const { headers } = await authState(page);
        const usersRes = await page.request.get('/api/users', { headers });
        const usersData = await usersRes.json();
        const created = usersData.data.find((u: { email: string }) => u.email === email);
        if (created) {
            await page.request.delete(`/api/users/${created.id}`, { headers });
        }
    });

    test('edit user via dialog', async ({ page }) => {
        // Create a user to edit
        const { headers } = await authState(page);
        const email = `editme-${Date.now()}@example.com`;
        const createRes = await page.request.post('/api/users', {
            headers,
            data: JSON.stringify({
                firstName: 'Edit',
                lastName: 'Me',
                email,
                password: 'Password123!',
                role: 'normal',
            }),
        });
        const created = await createRes.json();

        await page.goto('/admin/users');
        await expect(page.getByText('Edit Me')).toBeVisible();

        // Click edit button for the created user row
        const row = page.getByRole('row').filter({ hasText: 'Edit Me' });
        await row.getByTitle('Edit user').click();

        const dialog = page.getByRole('dialog');
        await expect(dialog).toBeVisible();
        await expect(dialog.getByRole('heading', { name: 'Edit user' })).toBeVisible();

        // Change last name
        await dialog.getByLabel('Last name').fill('Updated');
        await dialog.getByRole('button', { name: 'Save' }).click();

        await expect(dialog).not.toBeVisible();
        await expect(page.getByText('Edit Updated')).toBeVisible();

        // Cleanup
        await page.request.delete(`/api/users/${created.id}`, { headers });
    });

    test('delete user with confirm dialog', async ({ page }) => {
        // Create a user to delete
        const { headers } = await authState(page);
        const email = `deleteme-${Date.now()}@example.com`;
        await page.request.post('/api/users', {
            headers,
            data: JSON.stringify({
                firstName: 'Delete',
                lastName: 'Me',
                email,
                password: 'Password123!',
                role: 'normal',
            }),
        });

        await page.goto('/admin/users');
        const row = page.getByRole('row').filter({ hasText: email });
        await expect(row).toBeVisible();

        await row.getByTitle('Delete user').click();

        // Confirm dialog
        const dialog = page.getByRole('dialog');
        await expect(dialog.getByText('Delete this user? This cannot be undone.')).toBeVisible();

        // Delete button is gated until the user's email is typed to confirm
        const deleteButton = dialog.getByRole('button', { name: 'Delete' });
        await expect(deleteButton).toBeDisabled();
        await dialog.locator('#confirm-text').fill(email);
        await expect(deleteButton).toBeEnabled();
        await deleteButton.click();

        // User should be gone from the table
        await expect(row).not.toBeVisible();
    });

    test('admin can log in as another user', async ({ page }) => {
        // Create a user to impersonate (keep admin headers for cleanup afterwards)
        const { headers } = await authState(page);
        const email = `hijackme-${Date.now()}@example.com`;
        const createRes = await page.request.post('/api/users', {
            headers,
            data: JSON.stringify({
                firstName: 'Hijack',
                lastName: 'Me',
                email,
                password: 'Password123!',
                role: 'normal',
            }),
        });
        const created = await createRes.json();

        await page.goto('/admin/users');
        const row = page.getByRole('row').filter({ hasText: email });
        await expect(row).toBeVisible();

        // Logging in as the user replaces the session cookie of the admin
        const adminCookies = await page.context().cookies();
        await row.getByTitle('Log in as user').click();

        // Confirm dialog and proceed
        const dialog = page.getByRole('dialog');
        await expect(dialog.getByText('Hijack Me')).toBeVisible();
        await dialog.getByRole('button', { name: 'Log in as user' }).click();

        // Should be redirected to the app, now authenticated as the target user
        await expect(page).toHaveURL('/');
        const validateRes = await page.request.get('/api/auth/validate');
        const { user } = await validateRes.json();
        expect(user.email).toBe(email);

        // Cleanup with the original admin session
        await page.context().addCookies(adminCookies);
        await page.request.delete(`/api/users/${created.id}`, { headers });
    });

    test('admin link visible in navbar dropdown for admin user', async ({ page }) => {
        await page.goto('/');
        await page
            .locator('header button')
            .filter({ has: page.locator('.avatar') })
            .click();
        await expect(page.getByRole('button', { name: 'Admin', exact: true })).toBeVisible();
    });

    test('admin link in navbar dropdown navigates to admin users page', async ({ page }) => {
        await page.goto('/');
        await page
            .locator('header button')
            .filter({ has: page.locator('.avatar') })
            .click();
        await page.getByRole('button', { name: 'Admin', exact: true }).click();
        await expect(page).toHaveURL('/admin/users');
    });
});
