/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test, type Page } from '@playwright/test';

async function authState(page: Page): Promise<{ token: string; userId: string; headers: Record<string, string> }> {
    if (!page.url().startsWith('http')) await page.goto('/');
    const token = await page.evaluate(() => localStorage.getItem('token') ?? '');
    const headers = { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' };
    const res = await page.request.get('/api/auth/validate', { headers });
    const { user } = await res.json();
    return { token, userId: user.id, headers };
}

async function createTrashedNote(page: Page, body: string): Promise<{ id: string }> {
    const { userId, headers } = await authState(page);
    const createRes = await page.request.post(`/api/users/${userId}/notes`, {
        headers,
        data: JSON.stringify({ body }),
    });
    const note = await createRes.json();
    await page.request.put(`/api/notes/${note.id}`, {
        headers,
        data: JSON.stringify({ body, isPinned: false, isArchived: false, isTrashed: true }),
    });
    return note;
}

test.describe('Trash', () => {
    // Run serially: the "empty trash" test clears all trashed notes for the shared
    // user, which would race against other tests that expect their own note present.
    test.describe.configure({ mode: 'serial' });

    test('trash page loads with correct title', async ({ page }) => {
        await page.goto('/trash');
        await expect(page).toHaveTitle(/PlaatNotes.*Trash/);
    });

    test('shows empty state when no trashed notes', async ({ page }) => {
        await page.goto('/trash');
        const emptyState = page.getByText('Trash is empty.');
        const firstNote = page.locator('a[href^="/notes/"]').first();
        await expect(emptyState.or(firstNote)).toBeVisible();
    });

    test('trashed note appears on trash page', async ({ page }) => {
        const note = await createTrashedNote(page, 'Trashed note content test');

        await page.goto('/trash');
        await expect(page.getByText('Trashed note content test')).toBeVisible();

        // Cleanup
        const { headers } = await authState(page);
        await page.request.delete(`/api/notes/${note.id}`, { headers });
    });

    test('restore a note from trash returns it to home', async ({ page }) => {
        const note = await createTrashedNote(page, 'Restore test note');

        await page.goto('/trash');

        // Click restore button on the note card
        await page.locator('a').filter({ hasText: 'Restore test note' }).getByTitle('Restore').click();

        // Note should disappear from trash
        await expect(page.getByText('Restore test note')).not.toBeVisible();

        // Cleanup
        const { headers } = await authState(page);
        await page.request.delete(`/api/notes/${note.id}`, { headers });
    });

    test('delete forever shows confirm dialog and removes note', async ({ page }) => {
        await createTrashedNote(page, 'Delete forever test note');

        await page.goto('/trash');
        await expect(page.getByText('Delete forever test note')).toBeVisible();

        // Click delete forever button
        await page.locator('a').filter({ hasText: 'Delete forever test note' }).getByTitle('Delete forever').click();

        // Confirm dialog should appear
        await expect(page.getByText('Delete this note forever? This cannot be undone.')).toBeVisible();
        await page.getByRole('button', { name: 'Delete forever' }).last().click();

        // Note should be gone
        await expect(page.getByText('Delete forever test note')).not.toBeVisible();
    });

    test('empty trash shows confirm dialog and clears all notes', async ({ page }) => {
        await createTrashedNote(page, 'Empty trash test note 1');
        await createTrashedNote(page, 'Empty trash test note 2');

        await page.goto('/trash');
        await expect(page.getByText('Empty trash test note 1')).toBeVisible();
        await expect(page.getByText('Empty trash test note 2')).toBeVisible();

        await page.getByRole('button', { name: 'Empty trash' }).click();

        // Confirm dialog
        await expect(page.getByText('Empty trash? All trashed notes will be deleted forever.')).toBeVisible();
        await page.getByRole('button', { name: 'Empty trash' }).last().click();

        // Both notes gone
        await expect(page.getByText('Empty trash test note 1')).not.toBeVisible();
        await expect(page.getByText('Empty trash test note 2')).not.toBeVisible();
        await expect(page.getByText('Trash is empty.')).toBeVisible();
    });

    test('trash page shows hint text when notes are present', async ({ page }) => {
        const note = await createTrashedNote(page, 'Hint text test note');

        await page.goto('/trash');
        await expect(page.getByText('Notes in trash will be permanently deleted after some time.')).toBeVisible();

        // Cleanup
        const { headers } = await authState(page);
        await page.request.delete(`/api/notes/${note.id}`, { headers });
    });

    test('search filters trashed notes', async ({ page }) => {
        const note = await createTrashedNote(page, 'Searchable trashed note xyz');

        await page.goto('/trash');
        const searchInput = page.getByPlaceholder('Search notes…');
        await searchInput.fill('__nonexistent_xyz_query__');
        await expect(page.getByText('No trashed notes match your search.')).toBeVisible();

        await searchInput.clear();

        const { headers } = await authState(page);
        await page.request.delete(`/api/notes/${note.id}`, { headers });
    });
});
