/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Buffer } from 'node:buffer';
import { createHmac } from 'node:crypto';
import { type Page } from '@playwright/test';

export const TEST_SECRET = 'JBSWY3DPEHPK3PXP';

export async function authState(page: Page): Promise<{ userId: string; headers: Record<string, string> }> {
    if (!page.url().startsWith('http')) await page.goto('/');
    // The requests of the page share its session cookie, changing ones need the CSRF header
    const headers = { 'X-Requested-With': 'e2e', 'Content-Type': 'application/json' };
    const res = await page.request.get('/api/auth/validate', { headers });
    const { user } = await res.json();
    return { userId: user.id, headers };
}

export async function createAccount(page: Page, service: string, extra: Record<string, unknown> = {}): Promise<string> {
    const { userId, headers } = await authState(page);
    const res = await page.request.post(`/api/users/${userId}/accounts`, {
        headers,
        data: JSON.stringify({ otpType: 'totp', service, account: 'test@example.com', secret: TEST_SECRET, ...extra }),
    });
    return (await res.json()).id;
}

// Delete all accounts of the test user whose service starts with the prefix
export async function deleteAccounts(page: Page, prefix: string): Promise<void> {
    const { userId, headers } = await authState(page);
    const res = await page.request.get(`/api/users/${userId}/accounts`, { headers });
    const { data }: { data: Array<{ id: string; service: string }> } = await res.json();
    for (const account of data.filter((account) => account.service.startsWith(prefix))) {
        await page.request.delete(`/api/accounts/${account.id}`, { headers });
    }
}

// Reference TOTP (RFC 6238) implementation to check the codes the app shows
export function totp(secret: string, seconds: number, period = 30, digits = 6): string {
    const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
    let bits = '';
    for (const c of secret) bits += alphabet.indexOf(c).toString(2).padStart(5, '0');
    const key = Buffer.from(bits.match(/.{8}/g)!.map((byte) => parseInt(byte, 2)));
    const message = Buffer.alloc(8);
    message.writeBigUInt64BE(BigInt(Math.floor(seconds / period)));
    const hash = createHmac('sha1', key).update(message).digest();
    const value = hash.readUInt32BE(hash[hash.length - 1] & 0xf) & 0x7fffffff;
    return (value % 10 ** digits).toString().padStart(digits, '0');
}
