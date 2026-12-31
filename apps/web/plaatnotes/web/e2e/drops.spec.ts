/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Buffer } from 'node:buffer';
import { expect, test } from '@playwright/test';

test.describe('Drop', () => {
    test('registers this browser as a device', async ({ page }) => {
        await page.goto('/drops');
        await expect(page).toHaveTitle('PlaatNotes - Drop');
        await expect(page.getByLabel('Device name')).toHaveValue(/on /);
    });

    test('sends a text to my devices', async ({ page }) => {
        const text = `Drop text ${Date.now()}`;
        await page.goto('/drops');
        await page.getByPlaceholder('Or type a text or link…').fill(text);
        await page.getByRole('button', { name: 'Send', exact: true }).click();
        await expect(page.getByText('Sent!')).toBeVisible();

        const row = page.getByTestId('drop-row').filter({ hasText: text }).first();
        await expect(row).toBeVisible();
        await row.getByTitle('Delete').click();
        await expect(page.getByTestId('drop-row').filter({ hasText: text })).toHaveCount(0);
    });

    test('sends and downloads a file', async ({ page }) => {
        const name = `drop-${Date.now()}.txt`;
        await page.goto('/drops');
        await page.getByTestId('drop-file-input').setInputFiles({
            name,
            mimeType: 'text/plain',
            buffer: Buffer.from('Hello from the drop test'),
        });
        await expect(page.getByText(name)).toBeVisible();
        await page.getByRole('button', { name: 'Send', exact: true }).click();
        await expect(page.getByText('Sent!')).toBeVisible();

        const row = page.getByTestId('drop-row').filter({ hasText: name }).first();
        const download = page.waitForEvent('download');
        await row.getByTitle('Download').click();
        expect((await download).suggestedFilename()).toBe(name);

        await row.getByTitle('Delete').click();
    });

    test('sending to an unknown email fails', async ({ page }) => {
        await page.goto('/drops');
        await page.getByPlaceholder('Or type a text or link…').fill('Nobody gets this');
        await page.getByRole('button', { name: 'Someone else' }).click();
        await page.getByPlaceholder('Email of the PlaatNotes account').fill('nobody@example.com');
        await page.getByRole('button', { name: 'Send', exact: true }).click();
        await expect(page.getByText('There is no PlaatNotes account or device to send it to.')).toBeVisible();
    });
});
