/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Page } from '@playwright/test';

export async function authState(
    page: Page,
): Promise<{ token: string; userId: string; headers: Record<string, string> }> {
    if (!page.url().startsWith('http')) await page.goto('/');
    const token = await page.evaluate(() => localStorage.getItem('token') ?? '');
    const headers = { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' };
    const res = await page.request.get('/api/auth/validate', { headers });
    const { user } = await res.json();
    return { token, userId: user.id, headers };
}

export async function createNote(page: Page, fields: Record<string, any>): Promise<{ id: string }> {
    const { userId, headers } = await authState(page);
    const res = await page.request.post(`/api/users/${userId}/notes`, {
        headers,
        data: JSON.stringify(fields),
    });
    return res.json();
}

export async function deleteNote(page: Page, id: string): Promise<void> {
    const { headers } = await authState(page);
    await page.request.delete(`/api/notes/${id}`, { headers });
}

// The labels in the order of the note cards that have them
export async function noteOrder(page: Page, labels: string[]): Promise<string[]> {
    return page.locator('a[href^="/notes/"]').evaluateAll((els, expectedLabels) => {
        const order: string[] = [];
        // The grid has columns, the index of a card is its place in the reading order
        const index = (el: (typeof els)[number]) => Number(el.closest('[data-index]')?.getAttribute('data-index') ?? 0);
        for (const el of els.sort((a, b) => index(a) - index(b))) {
            const text = el.textContent ?? '';
            for (const label of expectedLabels) {
                if (text.includes(label)) {
                    order.push(label);
                    break;
                }
            }
        }
        return order;
    }, labels);
}
