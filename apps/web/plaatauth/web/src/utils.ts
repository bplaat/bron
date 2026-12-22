/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Copies text to the clipboard, with a fallback for insecure contexts without the clipboard API
export async function copyText(text: string): Promise<boolean> {
    try {
        await navigator.clipboard.writeText(text);
        return true;
    } catch {
        const textarea = document.createElement('textarea');
        textarea.value = text;
        document.body.appendChild(textarea);
        textarea.select();
        const ok = document.execCommand('copy');
        textarea.remove();
        return ok;
    }
}

const ICON_MIME_TYPES = ['image/png', 'image/jpeg'];
const MAX_ICON_SIZE = 256 * 1024;

// Reads a PNG or JPEG image file of at most 256 KiB as a data URL
export function readIconFile(file: File): Promise<string> {
    if (!ICON_MIME_TYPES.includes(file.type) || file.size > MAX_ICON_SIZE) {
        return Promise.reject(new Error('Unsupported icon file'));
    }
    return new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result as string);
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
    });
}

// The initials of a name for avatars
export function initials(name: string): string {
    const parts = name.trim().split(/\s+/).filter(Boolean);
    if (parts.length === 0) return '?';
    const first = parts[0][0];
    const last = parts.length > 1 ? parts[parts.length - 1][0] : '';
    return (first + last).toUpperCase();
}
