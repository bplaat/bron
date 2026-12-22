/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Buffer } from 'node:buffer';
import { createHmac } from 'node:crypto';
import { expect, type Page } from '@playwright/test';

export const PASSWORD = 'Password123!';

// Headers of API requests made with the cookies of the page
export const API_HEADERS = { 'X-Requested-With': 'PlaatAuth' };

export async function login(page: Page, username: string, password = PASSWORD) {
    await page.getByLabel('Username or email').fill(username);
    await page.getByLabel('Password').fill(password);
    await page.getByRole('button', { name: 'Sign in' }).click();
}

export async function loginAndWait(page: Page, username: string) {
    await page.goto('/login');
    await login(page, username);
    await expect(page).toHaveTitle('PlaatAuth - Apps');
}

// Reference TOTP (RFC 6238) implementation
export function totp(secret: string, seconds = Date.now() / 1000): string {
    const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
    let bits = '';
    for (const c of secret) bits += alphabet.indexOf(c).toString(2).padStart(5, '0');
    const key = Buffer.from(bits.match(/.{8}/g)!.map((byte) => parseInt(byte, 2)));
    const message = Buffer.alloc(8);
    message.writeBigUInt64BE(BigInt(Math.floor(seconds / 30)));
    const hash = createHmac('sha1', key).update(message).digest();
    const value = hash.readUInt32BE(hash[hash.length - 1] & 0xf) & 0x7fffffff;
    return (value % 10 ** 6).toString().padStart(6, '0');
}
