/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type DesktopTrackUrlResponse, type MediaTokenResponse, type Track } from '../../src-gen/api.ts';
import { getJson, request } from './api.service.ts';
import { t } from './i18n.service.ts';
import { $authUser, isDesktop } from './session.service.ts';
import { showToast } from './toast.service.ts';

const RENEW_BEFORE = 60 * 60 * 1000;
const RENEW_CHECK_INTERVAL = 5 * 60 * 1000;

const $mediaToken = signal<MediaTokenResponse | null>(null);

export async function refreshMediaToken() {
    if (isDesktop()) return;
    $mediaToken.value = await getJson<MediaTokenResponse>('/api/media-token');
}

function renewMediaToken() {
    const token = $mediaToken.value;
    if (!$authUser.value || !token || Date.parse(token.expiresAt) - Date.now() > RENEW_BEFORE) return;
    // When this fails the next check tries it again
    refreshMediaToken().catch(() => {});
}
setInterval(renewMediaToken, RENEW_CHECK_INTERVAL);
// Timers do not run while the device sleeps
document.addEventListener('visibilitychange', renewMediaToken);

function mediaUrl(path: string): string {
    // The desktop app answers the requests of the page itself
    if (isDesktop()) return path;
    return `${path}${path.includes('?') ? '&' : '?'}token=${encodeURIComponent($mediaToken.value?.token ?? '')}`;
}

export function trackUrl(track: Track): string {
    return mediaUrl(`/api/tracks/${track.id}/file`);
}

// What an audio element can play. On the desktop this can be the file itself, as some webviews only play those
export async function trackSource(track: Track): Promise<string> {
    if (!isDesktop()) return trackUrl(track);
    const source = await getJson<DesktopTrackUrlResponse>(`/api/desktop/tracks/${track.id}/url`).catch(() => null);
    return source?.url ?? trackUrl(track);
}

export function coverUrl(coverId: string, size: 128 | 512): string {
    return mediaUrl(`/api/covers/${coverId}?size=${size}`);
}

// Downloads with the session token in a header, so no url with a token gets in the download history
export async function downloadTrack(track: Track) {
    showToast(t('track.downloading', track.title));
    const res = await request(`/api/tracks/${track.id}/file?download=true`);
    const blob = res.ok ? await res.blob().catch(() => null) : null;
    if (!blob) {
        showToast(t(res.status === 404 ? 'player.missing' : 'track.download_failed', track.title), { error: true });
        return;
    }
    const link = document.createElement('a');
    link.href = URL.createObjectURL(blob);
    link.download = fileName(res.headers.get('Content-Disposition')) ?? track.title;
    link.click();
    // The browser needs the url until the download has started
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

function fileName(disposition: string | null): string | undefined {
    const encoded = disposition?.match(/filename\*=UTF-8''([^;]+)/i)?.[1];
    return encoded ? decodeURIComponent(encoded) : disposition?.match(/filename="([^"]+)"/i)?.[1];
}
