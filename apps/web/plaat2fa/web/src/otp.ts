/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type Account, type OtpAlgorithm } from '../src-gen/api.ts';

const BASE32_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
const STEAM_ALPHABET = '23456789BCDFGHJKMNPQRTVWXY';
const HASH_NAMES: Record<OtpAlgorithm, string> = { sha1: 'SHA-1', sha256: 'SHA-256', sha512: 'SHA-512' };

// The current unix time in seconds, which all codes share
export const $seconds = signal(Math.floor(Date.now() / 1000));
setInterval(() => {
    const seconds = Math.floor(Date.now() / 1000);
    if (seconds !== $seconds.value) $seconds.value = seconds;
}, 200);

// WebCrypto only exists in secure contexts, without it the server generates the codes
export const canGenerateLocally = window.crypto?.subtle !== undefined;

export function base32Decode(input: string): Uint8Array<ArrayBuffer> | null {
    const bytes: number[] = [];
    let buffer = 0;
    let bits = 0;
    for (const c of input.toUpperCase().replace(/[\s=-]/g, '')) {
        const value = BASE32_ALPHABET.indexOf(c);
        if (value === -1) return null;
        buffer = ((buffer << 5) | value) & 0xffff;
        bits += 5;
        if (bits >= 8) {
            bits -= 8;
            bytes.push((buffer >> bits) & 0xff);
        }
    }
    return new Uint8Array(bytes);
}

const keyCache = new Map<string, Promise<CryptoKey>>();

function importKey(secret: string, algorithm: OtpAlgorithm): Promise<CryptoKey> {
    const cacheKey = `${algorithm}:${secret}`;
    let key = keyCache.get(cacheKey);
    if (!key) {
        const bytes = base32Decode(secret) ?? new Uint8Array();
        key = crypto.subtle.importKey('raw', bytes, { name: 'HMAC', hash: HASH_NAMES[algorithm] }, false, ['sign']);
        keyCache.set(cacheKey, key);
    }
    return key;
}

type CodeParams = Pick<Account, 'otpType' | 'secret' | 'algorithm' | 'digits'>;

// Generate the HOTP code (RFC 4226) of a counter, TOTP and Steam codes use the time counter
export async function generateCode(params: CodeParams, counter: number): Promise<string> {
    const message = new DataView(new ArrayBuffer(8));
    message.setUint32(0, Math.floor(counter / 2 ** 32));
    message.setUint32(4, counter >>> 0);
    const hash = new Uint8Array(
        await crypto.subtle.sign('HMAC', await importKey(params.secret, params.algorithm), message),
    );
    const offset = hash[hash.length - 1] & 0xf;
    let value = new DataView(hash.buffer).getUint32(offset) & 0x7fffffff;
    if (params.otpType === 'steam') {
        let code = '';
        for (let i = 0; i < params.digits; i++) {
            code += STEAM_ALPHABET[value % STEAM_ALPHABET.length];
            value = Math.floor(value / STEAM_ALPHABET.length);
        }
        return code;
    }
    return (value % 10 ** params.digits).toString().padStart(params.digits, '0');
}

export function timeCounter(period: number, seconds: number): number {
    return Math.floor(seconds / period);
}

// Split a code in groups for readability: 123 456 or 1234 5678
export function formatCode(code: string): string {
    if (code.length < 6) return code;
    const half = Math.ceil(code.length / 2);
    return `${code.slice(0, half)} ${code.slice(half)}`;
}
