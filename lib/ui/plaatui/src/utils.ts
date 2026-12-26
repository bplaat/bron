/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Join truthy class names into a single className string. Typed loosely so it
// accepts plain strings, `cond && 'name'` short-circuits and preact's signal-ish
// `class` prop alike.
export function cx(...values: unknown[]): string {
    return values.filter(Boolean).join(' ');
}

// Dutch family-name particles (tussenvoegsels) and their abbreviations, sorted longest-first
// so that multi-word particles are matched before their shorter components.
// oxfmt-ignore
const SURNAME_PARTICLES = [
    'van der', 'van den', 'van de', 'van het', "van 't", 'van ter',
    'in het', "in 't", 'in de', 'in den',
    'op het', "op 't", 'op de', 'op den',
    'aan het', "aan 't", 'aan de', 'aan den',
    'uit het', "uit 't", 'uit de', 'uit den',
    'voor de', 'voor den', 'over de', 'over den', 'bij de', 'bij den',
    'v.d.', 'v.d', 'v/d', 'vd.', 'vd', 'v.',
    'van', 'de', 'den', 'der', 'het', "'t", 'te', 'ter', 'ten', 'v',
    'in', 'op', 'aan', 'uit', 'voor', 'over', 'bij',
];

// Returns the uppercase initial of the significant part of a last name,
// stripping leading family-name particles/affixes.
export function lastNameInitial(lastName: string): string {
    let name = lastName.trim();
    let progress = true;
    while (progress) {
        progress = false;
        const lower = name.toLowerCase();
        for (const particle of SURNAME_PARTICLES) {
            // Particle must be followed by a space and leave at least one character
            const prefix = particle + ' ';
            if (lower.startsWith(prefix) && name.length > prefix.length) {
                name = name.slice(prefix.length).trimStart();
                progress = true;
                break;
            }
        }
    }
    return (name[0] ?? lastName.trim()[0] ?? '').toUpperCase();
}

// The initials of a user for avatars, Bastiaan van der Plaat gives BP
export function userInitials(firstName: string, lastName: string): string {
    return (firstName.trim()[0] ?? '').toUpperCase() + lastNameInitial(lastName) || '?';
}

// The initials of a full name for avatars: the first word and the last name, which starts at
// its first particle or else is the last word
export function nameInitials(name: string): string {
    const [first = '', ...rest] = name.trim().split(/\s+/);
    const particle = rest.findIndex((word) => SURNAME_PARTICLES.includes(word.toLowerCase()));
    const lastName = particle >= 0 ? rest.slice(particle).join(' ') : (rest.at(-1) ?? '');
    return userInitials(first, lastName);
}

// Puts a scheme in front of an address without one, like music.example.com or localhost:8080. Like
// browsers, local addresses are secure origins without TLS, so they get http:// and others https://
export function withScheme(address: string): string {
    const value = address.trim();
    const scheme = /^[a-z][a-z0-9+.-]*:(.*)$/i.exec(value);
    if (value === '' || value.includes('://') || (scheme && !/^\d/.test(scheme[1]))) return value;
    const host = value
        .replace(/[/?#].*$/, '')
        .replace(/:\d+$/, '')
        .toLowerCase();
    const isLocal =
        host === 'localhost' || host.endsWith('.localhost') || host === '[::1]' || /^127(\.\d{1,3}){3}$/.test(host);
    return `${isLocal ? 'http' : 'https'}://${value}`;
}

// Copies text to the clipboard, with a fallback for insecure contexts without the clipboard API.
export async function copyText(text: string): Promise<boolean> {
    try {
        await navigator.clipboard.writeText(text);
        return true;
    } catch {
        const textarea = document.createElement('textarea');
        textarea.value = text;
        // An open modal makes everything outside it inert, then nothing would be selected
        (document.querySelector('dialog[open]') ?? document.body).appendChild(textarea);
        textarea.select();
        const ok = document.execCommand('copy');
        textarea.remove();
        return ok;
    }
}

// Like fetch, but a failed connection gives a 503 response, so callers only have to handle responses
export async function fetchResponse(url: string, init?: RequestInit): Promise<Response> {
    try {
        return await fetch(url, init);
    } catch (err) {
        if (init?.signal?.aborted) throw err;
        return new Response(null, { status: 503 });
    }
}

export const ICON_MIME_TYPES = ['image/png', 'image/jpeg'];

// Reads a PNG or JPEG image file of at most `maxSize` bytes as a data URL
export function readIconFile(file: File, maxSize: number): Promise<string> {
    if (!ICON_MIME_TYPES.includes(file.type) || file.size > maxSize) {
        return Promise.reject(new Error('Unsupported icon file'));
    }
    return new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result as string);
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
    });
}
