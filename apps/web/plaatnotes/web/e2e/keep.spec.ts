/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { expect, test } from '@playwright/test';
import { authState, createNote, deleteNote } from './helpers.ts';

test.describe('Quick notes, colors and checklists', () => {
    test('composer creates a note when it closes', async ({ page }) => {
        const label = `Composer note ${Date.now()}`;
        await page.goto('/');
        await page.getByRole('button', { name: 'Take a note…' }).click();
        await page.getByPlaceholder('Title').fill(label);
        await page.getByPlaceholder('Take a note…').fill('Written in the composer');
        const created = page.waitForResponse(
            (res) => res.url().endsWith('/notes') && res.request().method() === 'POST',
        );
        await page.getByRole('button', { name: 'Close' }).click();
        const note = await (await created).json();

        const card = page.getByTestId('note-card').filter({ hasText: label });
        await expect(card).toBeVisible();
        await expect(card).toContainText('Written in the composer');
        await deleteNote(page, note.id);
    });

    test('composer checklist continues items on enter', async ({ page }) => {
        const label = `Composer list ${Date.now()}`;
        await page.goto('/');
        await page.getByTitle('New checklist').first().click();
        await page.getByPlaceholder('Title').fill(label);
        const body = page.getByPlaceholder('Take a note…');
        await body.press('End');
        await body.pressSequentially('Milk');
        await body.press('Enter');
        await body.pressSequentially('Bread');
        await expect(body).toHaveValue('- [ ] Milk\n- [ ] Bread');

        const created = page.waitForResponse(
            (res) => res.url().endsWith('/notes') && res.request().method() === 'POST',
        );
        await page.getByRole('button', { name: 'Close' }).click();
        const note = await (await created).json();
        await expect(page.getByTestId('note-card').filter({ hasText: label }).getByRole('checkbox')).toHaveCount(2);
        await deleteNote(page, note.id);
    });

    test('checklist items can be checked on the card', async ({ page }) => {
        const label = `Card list ${Date.now()}`;
        const note = await createNote(page, { title: label, body: '- [ ] Eggs\n- [x] Butter' });
        await page.goto('/');
        const card = page.getByTestId('note-card').filter({ hasText: label });
        const eggs = card.getByRole('checkbox').first();
        await expect(eggs).toHaveAttribute('aria-checked', 'false');
        const saved = page.waitForResponse((res) => res.url().includes(`/api/notes/${note.id}`));
        await eggs.click();
        expect((await (await saved).json()).body).toBe('- [x] Eggs\n- [x] Butter');
        await expect(eggs).toHaveAttribute('aria-checked', 'true');
        await expect(page).toHaveURL('/');
        await deleteNote(page, note.id);
    });

    test('card color picker changes the note color', async ({ page }) => {
        const label = `Color note ${Date.now()}`;
        const note = await createNote(page, { title: label, body: 'Colorful' });
        await page.goto('/');
        const card = page.getByTestId('note-card').filter({ hasText: label });
        await card.hover();
        await card.getByTitle('Change color').click();
        await card.getByRole('option', { name: 'Teal' }).click();
        await expect(card).toHaveClass(/is-note-teal/);

        await page.reload();
        await expect(page.getByTestId('note-card').filter({ hasText: label })).toHaveClass(/is-note-teal/);
        await deleteNote(page, note.id);
    });

    test('archiving a note can be undone', async ({ page }) => {
        const label = `Undo note ${Date.now()}`;
        const note = await createNote(page, { title: label, body: 'Undo me' });
        await page.goto('/');
        const card = page.getByTestId('note-card').filter({ hasText: label });
        await card.hover();
        await card.getByTitle('Archive').click();
        await expect(card).not.toBeVisible();
        await page.getByRole('button', { name: 'Undo' }).click();
        await expect(page.getByTestId('note-card').filter({ hasText: label })).toBeVisible();

        const { headers } = await authState(page);
        await expect
            .poll(async () => (await (await page.request.get(`/api/notes/${note.id}`, { headers })).json()).isArchived)
            .toBe(false);
        await deleteNote(page, note.id);
    });

    test('list view shows the notes in one column', async ({ page }) => {
        await page.goto('/');
        await page.getByTitle('List view').click();
        await expect(page.getByTestId('note-grid').first()).toHaveClass(/is-list/);
        await page.getByTitle('Grid view').click();
        await expect(page.getByTestId('note-grid').first()).not.toHaveClass(/is-list/);
    });

    test('a heading line is the title of a note without title', async ({ page }) => {
        const label = `Heading note ${Date.now()}`;
        const note = await createNote(page, { body: `# ${label}\nThe body text` });
        await page.goto('/');
        const card = page.getByTestId('note-card').filter({ hasText: label });
        await expect(card.locator('.note-title')).toHaveText(label);
        await expect(card.locator('.note-snippet')).toHaveText('The body text');
        await deleteNote(page, note.id);
    });
});
